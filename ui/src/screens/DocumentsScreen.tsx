import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type DragEvent,
  type RefObject,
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
import { DocumentFilterColumn, type DocumentFilter } from "./DocumentFilterColumn";
import { DocumentLinksEditor, type RecordRef } from "./DocumentLinksEditor";
import { DocumentViewer } from "./DocumentViewer";
import { SlideOver } from "./SlideOver";
import { createLoadLimiter, useDocumentBlobUrl, type LoadLimiter } from "./useDocumentBlobUrl";

const SEARCH_DELAY_MS = 300;
const MAX_THUMBNAIL_LOADS = 4;

type ViewableDocument = DocumentDto & { viewableMime: string };
type BrowseArgs = CommandArgs<"browse_documents">;

function browseArgs(search: string, filter: DocumentFilter): BrowseArgs {
  return {
    search: search === "" ? null : search,
    unlinkedOnly: filter.kind === "unlinked",
    recordKind: filter.kind === "record" ? filter.recordKind : null,
    recordId: filter.kind === "record" ? filter.recordId : null,
  };
}

function uploadHeaders(file: File, bytes: Uint8Array, filter: DocumentFilter): AttachDocumentHeaders {
  const headers: AttachDocumentHeaders = {
    fileName: encodeURIComponent(file.name),
    mime: file.type || "application/octet-stream",
    byteLength: String(bytes.byteLength),
  };
  if (filter.kind === "record") {
    headers.entityKind = filter.recordKind;
    headers.entityId = String(filter.recordId);
  }
  return headers;
}

async function uploadEach(
  callRaw: RawCall,
  files: File[],
  filter: DocumentFilter,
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
      const attached = await callRaw("attach_document", bytes, uploadHeaders(file, bytes, filter));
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

function isViewable(document: DocumentDto): document is ViewableDocument {
  return document.viewableMime !== null;
}

function placeholderText(viewableMime: string | null): string {
  return viewableMime === "application/pdf" ? "PDF" : "File";
}

function useInView(ref: RefObject<HTMLElement | null>): boolean {
  const [inView, setInView] = useState(false);

  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    const observer = new IntersectionObserver(
      (entries) => setInView(entries[entries.length - 1].isIntersecting),
      { rootMargin: "200px" },
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref]);

  return inView;
}

interface ThumbnailProps {
  call: Call;
  document: DocumentDto;
  limiter: LoadLimiter;
  tileRef: RefObject<HTMLElement | null>;
}

function Thumbnail({ call, document, limiter, tileRef }: ThumbnailProps) {
  const inView = useInView(tileRef);
  const mime = document.viewableMime ?? "";
  const url = useDocumentBlobUrl(call, inView ? document.id : null, mime, { limiter });

  return url === null ? (
    <span className="doc-tile-placeholder">Image</span>
  ) : (
    <img className="doc-tile-image" src={url} alt="" />
  );
}

interface TileProps {
  call: Call;
  document: DocumentDto;
  limiter: LoadLimiter;
  highlighted: boolean;
  confirming: boolean;
  onOpen: (document: ViewableDocument) => void;
  onEditLinks: () => void;
  onAskDelete: () => void;
  onCancelDelete: () => void;
  onDelete: () => void;
}

function DocumentTile({
  call,
  document,
  limiter,
  highlighted,
  confirming,
  onOpen,
  onEditLinks,
  onAskDelete,
  onCancelDelete,
  onDelete,
}: TileProps) {
  const tileRef = useRef<HTMLLIElement>(null);
  const isImage = document.viewableMime?.startsWith("image/") ?? false;

  useEffect(() => {
    if (highlighted) tileRef.current?.scrollIntoView({ block: "center", behavior: "smooth" });
  }, [highlighted]);

  return (
    <li ref={tileRef} className={highlighted ? "doc-tile doc-tile-highlight" : "doc-tile"}>
      <button
        type="button"
        className="doc-tile-open"
        aria-label={`Open ${document.originalName}`}
        disabled={!isViewable(document)}
        onClick={() => isViewable(document) && onOpen(document)}
      >
        <span className="doc-tile-thumb">
          {isImage ? (
            <Thumbnail call={call} document={document} limiter={limiter} tileRef={tileRef} />
          ) : (
            <span className="doc-tile-placeholder">{placeholderText(document.viewableMime)}</span>
          )}
        </span>
        <span className="doc-tile-name">{document.originalName}</span>
      </button>
      {confirming ? (
        <span className="doc-tile-confirm" role="group" aria-label="Confirm delete">
          <span>Delete this document and its links?</span>
          <button type="button" className="btn-small ghost" onClick={onDelete}>
            Yes, delete
          </button>
          <button type="button" className="btn-ghost" onClick={onCancelDelete}>
            Cancel
          </button>
        </span>
      ) : (
        <span className="doc-tile-actions">
          <button type="button" className="btn-ghost" onClick={onEditLinks}>
            Link to…
          </button>
          <button type="button" className="btn-ghost" onClick={onAskDelete}>
            Delete
          </button>
        </span>
      )}
    </li>
  );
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
  const [filter, setFilter] = useState<DocumentFilter>({ kind: "all" });
  const [browsed, setBrowsed] = useState<BrowseDocumentsDto | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [viewing, setViewing] = useState<ViewableDocument | null>(null);
  const [editingLinks, setEditingLinks] = useState<DocumentDto | null>(null);
  const [confirmingDelete, setConfirmingDelete] = useState<number | null>(null);
  const [uploading, setUploading] = useState<UploadProgress | null>(null);
  const [report, setReport] = useState<BatchReport | null>(null);
  const [highlighted, setHighlighted] = useState<number | null>(null);
  const latestRequest = useRef(0);
  const highlightAfterBrowse = useRef<number | null>(null);
  const limiter = useMemo(() => createLoadLimiter(MAX_THUMBNAIL_LOADS), []);

  useEffect(() => {
    const timer = setTimeout(() => setSearch(searchText), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [searchText]);

  const args = useMemo(() => browseArgs(search, filter), [search, filter]);

  const browse = useCallback(
    async (request: BrowseArgs) => {
      const requestNumber = ++latestRequest.current;
      try {
        const result = await call("browse_documents", request);
        if (requestNumber !== latestRequest.current) return;
        setBrowsed(result);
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

  const showRefusal = useCallback((message: string | null) => setRefusal(message), []);

  const remove = async (documentId: number) => {
    setConfirmingDelete(null);
    setRefusal(null);
    if (viewing?.id === documentId) setViewing(null);
    try {
      await call("delete_document", { documentId });
    } catch (failure) {
      setRefusal(errorMessage(failure));
      return;
    }
    await browse(args);
  };

  const openViewer = (document: ViewableDocument) => {
    setEditingLinks(null);
    setViewing(document);
  };

  const openLinks = (document: DocumentDto) => {
    setRefusal(null);
    setViewing(null);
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
    const result = await uploadEach(callRaw, files, filter, (done) => setUploading({ done, total: files.length }));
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

  const seeExisting = (documentId: number) => {
    highlightAfterBrowse.current = documentId;
    setHighlighted(null);
    setSearchText("");
    setSearch("");
    setFilter({ kind: "all" });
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
      {refusal && !viewing && !editingLinks && (
        <p className="doc-gallery-error" role="alert">
          {refusal}
        </p>
      )}
      <div className="doc-gallery-body">
        <DocumentFilterColumn
          browsed={browsed}
          filter={filter}
          searchText={searchText}
          onSearchText={setSearchText}
          onFilter={setFilter}
        />
        {browsed === null ? (
          <p className="doc-gallery-note">Loading documents…</p>
        ) : browsed.documents.length === 0 ? (
          <p className="doc-gallery-note">No documents match.</p>
        ) : (
          <ul className="doc-gallery-grid" aria-label="Documents">
            {browsed.documents.map((document) => (
              <DocumentTile
                key={document.id}
                call={call}
                document={document}
                limiter={limiter}
                highlighted={highlighted === document.id}
                confirming={confirmingDelete === document.id}
                onOpen={openViewer}
                onEditLinks={() => openLinks(document)}
                onAskDelete={() => setConfirmingDelete(document.id)}
                onCancelDelete={() => setConfirmingDelete(null)}
                onDelete={() => void remove(document.id)}
              />
            ))}
          </ul>
        )}
      </div>
      {viewing && (
        <SlideOver title={viewing.originalName} refusal={refusal} onClose={() => setViewing(null)}>
          <DocumentViewer
            key={viewing.id}
            call={call}
            document={viewing}
            onClose={() => setViewing(null)}
            onRefusal={showRefusal}
          />
        </SlideOver>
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
