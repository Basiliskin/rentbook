import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type DragEvent,
} from "react";
import {
  errorMessage,
  type AttachDocumentHeaders,
  type BrowseDocumentsDto,
  type CommandArgs,
  type DocumentDto,
} from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { BatchUploadReport, refusalOf, type BatchReport } from "./BatchUploadReport";
import { DocumentLinkDialog } from "./DocumentLinkDialog";
import { DocumentFilterBar, NO_PICKS, type DocumentPicks, type RecordPick } from "./DocumentFilterBar";
import { DocumentLinksEditor, type RecordRef } from "./DocumentLinksEditor";
import { DocumentSelectionTray } from "./DocumentSelectionTray";
import { DocumentTile } from "./DocumentTile";
import { PreviewWindow } from "./PreviewWindow";
import { SlideOver } from "./SlideOver";
import {
  NOTHING_SELECTED,
  allShownSelected,
  deselectShown,
  keepShown,
  selectAllShown,
  selectRange,
  toggle,
  type Selection,
} from "./documentSelection";
import { createLoadLimiter } from "./useDocumentBlobUrl";

const SEARCH_DELAY_MS = 300;
const MAX_THUMBNAIL_LOADS = 4;

type BrowseArgs = CommandArgs<"browse_documents">;

function browseArgs(search: string, picks: DocumentPicks): BrowseArgs {
  return { filter: { search: search === "" ? null : search, ...picks } };
}

function dropTarget(picks: DocumentPicks): RecordPick | null {
  return picks.records.length === 1 ? picks.records[0] : null;
}

function uploadHeaders(file: File, bytes: Uint8Array, target: RecordPick | null): AttachDocumentHeaders {
  const headers: AttachDocumentHeaders = {
    fileName: encodeURIComponent(file.name),
    mime: file.type || "application/octet-stream",
    byteLength: String(bytes.byteLength),
  };
  if (target) {
    headers.entityKind = target.kind;
    headers.entityId = String(target.id);
  }
  return headers;
}

async function uploadEach(
  callRaw: RawCall,
  files: File[],
  target: RecordPick | null,
  onProgress: (done: number) => void,
): Promise<BatchReport> {
  const report: BatchReport = { saved: 0, linked: [], alreadyHere: [], refused: [] };
  for (const [index, file] of files.entries()) {
    onProgress(index);
    let bytes: Uint8Array;
    try {
      bytes = new Uint8Array(await file.arrayBuffer());
    } catch {
      report.refused.push({ fileName: file.name, kind: "unreadable" });
      continue;
    }
    try {
      const attached = await callRaw("attach_document", bytes, uploadHeaders(file, bytes, target));
      const stored = { fileName: file.name, storedName: attached.originalName };
      if (attached.outcome === "linked") report.linked.push(stored);
      else if (attached.outcome === "alreadyOnRecord") report.alreadyHere.push(stored);
      else report.saved += 1;
    } catch (failure) {
      report.refused.push(refusalOf(file.name, failure));
    }
  }
  return report;
}

interface DocumentsScreenProps {
  call: Call;
  callRaw: RawCall;
}

interface UploadProgress {
  done: number;
  total: number;
}

export function DocumentsScreen({ call, callRaw }: DocumentsScreenProps) {
  const [searchText, setSearchText] = useState("");
  const [search, setSearch] = useState("");
  const [picks, setPicks] = useState<DocumentPicks>(NO_PICKS);
  const [browsed, setBrowsed] = useState<BrowseDocumentsDto | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [previewId, setPreviewId] = useState<number | null>(null);
  const [editingLinks, setEditingLinks] = useState<DocumentDto | null>(null);
  const [confirmingDelete, setConfirmingDelete] = useState<number | null>(null);
  const [uploading, setUploading] = useState<UploadProgress | null>(null);
  const [report, setReport] = useState<BatchReport | null>(null);
  const [highlighted, setHighlighted] = useState<number | null>(null);
  const [selected, setSelected] = useState<Selection>(NOTHING_SELECTED);
  const [linking, setLinking] = useState<DocumentDto[] | null>(null);
  const selectionAnchor = useRef<number | null>(null);
  const latestRequest = useRef(0);
  const highlightAfterBrowse = useRef<number | null>(null);
  const limiter = useMemo(() => createLoadLimiter(MAX_THUMBNAIL_LOADS), []);

  useEffect(() => {
    const timer = setTimeout(() => setSearch(searchText), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [searchText]);

  const args = useMemo(() => browseArgs(search, picks), [search, picks]);

  const browse = useCallback(
    async (request: BrowseArgs) => {
      const requestNumber = ++latestRequest.current;
      try {
        const result = await call("browse_documents", request);
        if (requestNumber !== latestRequest.current) return;
        setBrowsed(result);
        setSelected((current) => keepShown(current, result.documents.map((document) => document.id)));
        if (highlightAfterBrowse.current !== null) {
          setHighlighted(highlightAfterBrowse.current);
          highlightAfterBrowse.current = null;
        }
      } catch (failure) {
        if (requestNumber === latestRequest.current) setRefusal(errorMessage(failure));
      }
    },
    [call],
  );

  useEffect(() => {
    void browse(args);
  }, [browse, args]);

  const currentArgs = useRef(args);
  currentArgs.current = args;

  const remove = async (documentId: number) => {
    setConfirmingDelete(null);
    setRefusal(null);
    try {
      await call("delete_document", { documentId });
    } catch (failure) {
      setRefusal(errorMessage(failure));
      return;
    }
    await browse(args);
  };

  const openPreview = (documentId: number) => {
    setEditingLinks(null);
    setPreviewId(documentId);
  };

  const openLinks = (document: DocumentDto) => {
    setRefusal(null);
    setPreviewId(null);
    setEditingLinks(document);
  };

  const closeLinks = () => {
    setRefusal(null);
    setEditingLinks(null);
  };

  const changeLink = async (
    command: "link_document" | "unlink_document",
    documentId: number,
    { kind, id }: RecordRef,
  ) => {
    setRefusal(null);
    try {
      const updated = await call(command, { documentId, kind, entityId: id });
      setEditingLinks((open) => (open?.id === documentId ? updated : open));
    } catch (failure) {
      setRefusal(errorMessage(failure));
      return;
    }
    // The search typed before the change may have been applied while it ran.
    await browse(currentArgs.current);
  };

  const upload = async (files: File[]) => {
    if (files.length === 0 || uploading) return;
    setRefusal(null);
    setReport(null);
    setHighlighted(null);
    setUploading({ done: 0, total: files.length });
    const result = await uploadEach(callRaw, files, dropTarget(picks), (done) => setUploading({ done, total: files.length }));
    await browse(args);
    setUploading(null);
    setReport(result);
  };

  const pickFiles = (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    const files = Array.from(input.files ?? []);
    input.value = "";
    void upload(files);
  };

  const acceptDrag = (event: DragEvent) => event.preventDefault();

  const dropFiles = (event: DragEvent) => {
    event.preventDefault();
    void upload(Array.from(event.dataTransfer?.files ?? []));
  };

  const clearAll = () => {
    setSearchText("");
    setSearch("");
    setPicks(NO_PICKS);
  };

  const shownIds = useMemo(() => browsed?.documents.map((document) => document.id) ?? [], [browsed]);
  const selecting = selected.size > 0;

  const select = (documentId: number, range: boolean) => {
    const anchor = selectionAnchor.current;
    setSelected((current) =>
      range ? selectRange(current, shownIds, anchor, documentId) : toggle(current, documentId),
    );
    selectionAnchor.current = documentId;
  };

  const clearSelection = () => {
    setSelected(NOTHING_SELECTED);
    selectionAnchor.current = null;
  };

  const openLinkDialog = () => {
    setLinking(browsed?.documents.filter((document) => selected.has(document.id)) ?? null);
  };

  const reload = useCallback(() => browse(currentArgs.current), [browse]);

  const appliedLinks = async () => {
    setLinking(null);
    await browse(currentArgs.current);
  };

  const seeExisting = (documentId: number) => {
    highlightAfterBrowse.current = documentId;
    setHighlighted(null);
    clearAll();
  };

  return (
    <section className="doc-gallery" onDragOver={acceptDrag} onDrop={dropFiles}>
      <h2 className="doc-gallery-title">Documents</h2>
      <div className="doc-gallery-toolbar">
        <label className={uploading ? "btn-secondary doc-upload is-busy" : "btn-secondary doc-upload"}>
          Add files
          <input type="file" multiple disabled={uploading !== null} onChange={pickFiles} />
        </label>
        <span className="doc-gallery-note">
          {uploading
            ? `Uploading ${uploading.done + 1} of ${uploading.total}…`
            : "or drop files anywhere on this page"}
        </span>
      </div>
      {report && (
        <BatchUploadReport report={report} onSeeExisting={seeExisting} onDismiss={() => setReport(null)} />
      )}
      {refusal && previewId === null && !editingLinks && (
        <p className="doc-gallery-error" role="alert">
          {refusal}
        </p>
      )}
      <DocumentFilterBar
        browsed={browsed}
        searchText={searchText}
        picks={picks}
        onSearchText={setSearchText}
        onPicks={setPicks}
        onClearAll={clearAll}
      />
      {browsed === null ? (
        <p className="doc-gallery-note">Loading documents…</p>
      ) : browsed.documents.length === 0 ? (
        <p className="doc-gallery-note">No documents match.</p>
      ) : (
        <ul className={selecting ? "doc-gallery-grid is-selecting" : "doc-gallery-grid"} aria-label="Documents">
          {browsed.documents.map((document) => (
            <DocumentTile
              key={document.id}
              call={call}
              document={document}
              limiter={limiter}
              highlighted={highlighted === document.id}
              confirming={confirmingDelete === document.id}
              selected={selected.has(document.id)}
              selecting={selecting}
              onOpen={() => openPreview(document.id)}
              onSelect={(range) => select(document.id, range)}
              onEditLinks={() => openLinks(document)}
              onAskDelete={() => setConfirmingDelete(document.id)}
              onCancelDelete={() => setConfirmingDelete(null)}
              onDelete={() => void remove(document.id)}
            />
          ))}
        </ul>
      )}
      {selecting && (
        <DocumentSelectionTray
          selectedCount={selected.size}
          shownCount={shownIds.length}
          allShownSelected={allShownSelected(selected, shownIds)}
          onSelectAllShown={() => setSelected((current) => selectAllShown(current, shownIds))}
          onDeselectShown={() => setSelected((current) => deselectShown(current, shownIds))}
          onClear={clearSelection}
          onLinkTo={openLinkDialog}
        />
      )}
      {linking && browsed && (
        <DocumentLinkDialog
          call={call}
          documents={linking}
          records={browsed.records}
          onApplied={() => void appliedLinks()}
          onClose={() => setLinking(null)}
        />
      )}
      {previewId !== null && browsed && (
        <PreviewWindow
          call={call}
          documents={browsed.documents}
          startId={previewId}
          records={browsed.records}
          selected={selected}
          onToggleSelect={(documentId) => select(documentId, false)}
          onClearSelection={clearSelection}
          onReload={reload}
          onClose={() => setPreviewId(null)}
        />
      )}
      {editingLinks && browsed && (
        <SlideOver title={`Link ${editingLinks.originalName} to…`} refusal={refusal} onClose={closeLinks}>
          <DocumentLinksEditor
            key={editingLinks.id}
            links={editingLinks.links}
            records={browsed.records}
            onLink={(record) => changeLink("link_document", editingLinks.id, record)}
            onUnlink={(record) => changeLink("unlink_document", editingLinks.id, record)}
          />
        </SlideOver>
      )}
    </section>
  );
}
