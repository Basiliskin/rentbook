import { useEffect, useRef, useState, type MouseEvent } from "react";
import { errorMessage, type DocumentDto, type DocumentFileType, type DocumentLinkDto, type RecordRowDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { BulkDeleteConfirm } from "./BulkDeleteConfirm";
import { DocumentLinkDialog } from "./DocumentLinkDialog";
import { PreviewDocumentFields } from "./PreviewDocumentFields";
import type { Selection } from "./documentSelection";
import { useDocumentBlobUrl } from "./useDocumentBlobUrl";

const TYPE_LABEL: Record<DocumentFileType, string> = { image: "Image", pdf: "PDF", other: "File" };

const KB = 1024;
const MB = 1024 * KB;

function formatByteSize(bytes: number): string {
  if (bytes < KB) return `${bytes} B`;
  if (bytes < MB) return `${(bytes / KB).toFixed(1)} KB`;
  return `${(bytes / MB).toFixed(1)} MB`;
}

function isTextField(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName);
}

interface StageProps {
  call: Call;
  document: DocumentDto & { viewableMime: string };
  onFailure: (message: string) => void;
}

function PreviewStage({ call, document, onFailure }: StageProps) {
  const url = useDocumentBlobUrl(call, document.id, document.viewableMime, { onFailure });
  if (url === null) return <p className="preview-window-note">Opening…</p>;
  return document.viewableMime.startsWith("image/") ? (
    <img className="preview-window-image" src={url} alt={document.originalName} />
  ) : (
    <iframe className="preview-window-frame" src={url} title={document.originalName} />
  );
}

interface PreviewWindowProps {
  call: Call;
  /** The shown Documents, in the order browse_documents returned them. */
  documents: DocumentDto[];
  /** The shown Documents that are Evidence, from the same browse_documents answer. */
  evidenceIds: number[];
  startId: number;
  records: RecordRowDto[];
  selected: Selection;
  onToggleSelect: (documentId: number) => void;
  onClearSelection: () => void;
  onDeleteSelection: () => Promise<void>;
  onReload: () => Promise<void>;
  onClose: () => void;
}

export function PreviewWindow({
  call,
  documents,
  evidenceIds,
  startId,
  records,
  selected,
  onToggleSelect,
  onClearSelection,
  onDeleteSelection,
  onReload,
  onClose,
}: PreviewWindowProps) {
  const [currentId, setCurrentId] = useState(startId);
  const [linking, setLinking] = useState<DocumentDto[] | null>(null);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [confirmingBulkDelete, setConfirmingBulkDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const windowRef = useRef<HTMLDivElement>(null);
  const lastIndex = useRef(0);

  const found = documents.findIndex((document) => document.id === currentId);
  // A reload can drop the current Document from the shown list; stay at the same position.
  const index = found >= 0 ? found : Math.min(lastIndex.current, documents.length - 1);
  const current = index >= 0 ? documents[index] : null;
  const total = documents.length;

  useEffect(() => {
    if (index < 0) onClose();
    else lastIndex.current = index;
  });

  useEffect(() => {
    windowRef.current?.focus();
  }, []);

  const show = (target: number) => {
    const next = documents[target];
    if (!next) return;
    setCurrentId(next.id);
    setConfirmingDelete(false);
    setRefusal(null);
  };

  const keys = useRef<(event: KeyboardEvent) => void>(() => undefined);
  keys.current = (event: KeyboardEvent) => {
    if (linking || isTextField(event.target) || !current) return;
    if (confirmingDelete || confirmingBulkDelete) {
      if (event.key === "Escape") {
        setConfirmingDelete(false);
        setConfirmingBulkDelete(false);
      }
      return;
    }
    if (event.key === "ArrowLeft") show(index - 1);
    else if (event.key === "ArrowRight") show(index + 1);
    else if (event.key === " " || event.key === "x" || event.key === "X") onToggleSelect(current.id);
    else if (event.key === "Escape") onClose();
    else return;
    event.preventDefault();
  };

  useEffect(() => {
    const listener = (event: KeyboardEvent) => keys.current(event);
    document.addEventListener("keydown", listener);
    return () => document.removeEventListener("keydown", listener);
  }, []);

  if (!current) return null;

  const isSelected = selected.has(current.id);
  const isEvidence = evidenceIds.includes(current.id);
  const selectedDocuments = documents.filter((document) => selected.has(document.id));

  const closeOnBackdrop = (event: MouseEvent) => {
    if (event.target === event.currentTarget) onClose();
  };

  const unlink = async (link: DocumentLinkDto) => {
    setBusy(true);
    setRefusal(null);
    try {
      await call("unlink_document", { documentId: current.id, kind: link.kind, entityId: link.id });
      await onReload();
    } catch (failure) {
      setRefusal(errorMessage(failure));
    } finally {
      setBusy(false);
      windowRef.current?.focus();
    }
  };

  const remove = async () => {
    const following = documents[index + 1]?.id ?? null;
    setBusy(true);
    setRefusal(null);
    try {
      await call("delete_document", { documentId: current.id });
    } catch (failure) {
      setRefusal(errorMessage(failure));
      setBusy(false);
      return;
    }
    await onReload();
    setBusy(false);
    setConfirmingDelete(false);
    if (following === null) {
      onClose();
      return;
    }
    setCurrentId(following);
    windowRef.current?.focus();
  };

  const deleteSelection = async () => {
    const closing = selected.has(current.id);
    setBusy(true);
    setRefusal(null);
    try {
      await onDeleteSelection();
    } catch (failure) {
      setRefusal(errorMessage(failure));
      setBusy(false);
      return;
    }
    if (closing) {
      onClose();
      return;
    }
    setBusy(false);
    setConfirmingBulkDelete(false);
    windowRef.current?.focus();
  };

  const askDelete = () => {
    setConfirmingBulkDelete(false);
    setConfirmingDelete(true);
  };

  const askBulkDelete = () => {
    setConfirmingDelete(false);
    setConfirmingBulkDelete(true);
  };

  const cancelBulkDelete = () => {
    setConfirmingBulkDelete(false);
    windowRef.current?.focus();
  };

  const linked = async () => {
    setLinking(null);
    await onReload();
    windowRef.current?.focus();
  };

  const closeLinking = () => {
    setLinking(null);
    windowRef.current?.focus();
  };

  const cancelDelete = () => {
    setConfirmingDelete(false);
    windowRef.current?.focus();
  };

  const { viewableMime } = current;

  return (
    <div className="preview-window-backdrop" onMouseDown={closeOnBackdrop}>
      <div
        ref={windowRef}
        className="preview-window"
        role="dialog"
        aria-modal="true"
        aria-label={current.originalName}
        tabIndex={-1}
      >
        <header className="preview-window-head">
          <div className="preview-window-nav">
            <button type="button" className="btn-secondary" aria-label="Previous" disabled={index === 0} onClick={() => show(index - 1)}>
              ‹
            </button>
            <span>
              {index + 1} of {total}
            </span>
            <button type="button" className="btn-secondary" aria-label="Next" disabled={index === total - 1} onClick={() => show(index + 1)}>
              ›
            </button>
          </div>
          <h2 className="preview-window-name">{current.originalName}</h2>
          <button
            type="button"
            className={isSelected ? "btn-secondary preview-window-select is-on" : "btn-secondary preview-window-select"}
            aria-pressed={isSelected}
            onClick={() => onToggleSelect(current.id)}
          >
            {isSelected ? "Selected" : "Select"}
          </button>
          <button type="button" className="btn-ghost" aria-label="Close" onClick={onClose}>
            ✕
          </button>
        </header>
        <div className="preview-window-body">
          <div className="preview-window-stage">
            {viewableMime === null ? (
              <p className="preview-window-note">This file can't be previewed here</p>
            ) : (
              <PreviewStage key={current.id} call={call} document={{ ...current, viewableMime }} onFailure={setRefusal} />
            )}
          </div>
          <aside className="preview-window-side" aria-label="Details">
            <PreviewDocumentFields key={current.id} call={call} document={current} onReload={onReload} onRefusal={setRefusal} />
            <h3>Linked to</h3>
            {current.links.length === 0 && !isEvidence ? (
              <p className="preview-window-muted">Not linked to any record.</p>
            ) : (
              <ul className="preview-window-chips">
                {isEvidence && <li className="preview-window-evidence">Evidence</li>}
                {current.links.map((link) => (
                  <li key={`${link.kind}:${link.id}`} className="preview-window-chip">
                    <span>{link.label}</span>
                    <button
                      type="button"
                      aria-label={`Unlink from ${link.label}`}
                      disabled={busy}
                      onClick={() => void unlink(link)}
                    >
                      ✕
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <button type="button" className="btn-ghost preview-window-add" onClick={() => setLinking([current])}>
              + Link to…
            </button>
            <p className="preview-window-muted">
              {TYPE_LABEL[current.fileType]} · {formatByteSize(current.size)} · {current.addedAt}
            </p>
            {refusal && (
              <p className="preview-window-error" role="alert">
                {refusal}
              </p>
            )}
            {confirmingDelete ? (
              <div className="preview-window-ask-delete" role="group" aria-label="Confirm delete">
                <span>Delete this document and its links?</span>
                <button type="button" className="btn-small ghost" disabled={busy} onClick={() => void remove()}>
                  Yes, delete
                </button>
                <button type="button" className="btn-ghost" onClick={cancelDelete}>
                  Cancel
                </button>
              </div>
            ) : (
              <button type="button" className="btn-ghost preview-window-delete" onClick={askDelete}>
                Delete document…
              </button>
            )}
          </aside>
        </div>
        <footer className="preview-window-foot">
          <span className="preview-window-muted">← → flip · Space select · Esc close</span>
          {selectedDocuments.length > 0 && (
            <div className="preview-window-selection" role="region" aria-label="Selection">
              <strong>{selectedDocuments.length} selected</strong>
              {confirmingBulkDelete ? (
                <BulkDeleteConfirm
                  count={selectedDocuments.length}
                  busy={busy}
                  onYes={() => void deleteSelection()}
                  onCancel={cancelBulkDelete}
                />
              ) : (
                <>
                  <button type="button" className="btn-small" onClick={() => setLinking(selectedDocuments)}>
                    Link {selectedDocuments.length} to…
                  </button>
                  <button type="button" className="btn-ghost" onClick={askBulkDelete}>
                    Delete
                  </button>
                  <button type="button" className="btn-ghost" onClick={onClearSelection}>
                    Clear
                  </button>
                </>
              )}
            </div>
          )}
        </footer>
      </div>
      {linking && (
        <DocumentLinkDialog
          call={call}
          documents={linking}
          records={records}
          onApplied={() => void linked()}
          onClose={closeLinking}
        />
      )}
    </div>
  );
}
