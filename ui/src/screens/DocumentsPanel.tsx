import { useCallback, useEffect, useRef, useState, type ChangeEvent } from "react";
import { errorMessage, type DocumentDto, type DocumentEntityKind } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { storedFileNotice } from "./BatchUploadReport";
import { DocumentPicker } from "./DocumentPicker";
import { DocumentViewer } from "./DocumentViewer";

interface DocumentsPanelProps {
  call: Call;
  callRaw: RawCall;
  entityKind: DocumentEntityKind;
  entityId: number;
  onRefusal: (message: string | null) => void;
}

interface RecordNotice {
  entityKind: DocumentEntityKind;
  entityId: number;
  text: string | null;
}

type ViewableDocument = DocumentDto & { viewableMime: string };

const KB = 1024;
const MB = 1024 * KB;

function formatByteSize(bytes: number): string {
  if (bytes < KB) return `${bytes} B`;
  if (bytes < MB) return `${(bytes / KB).toFixed(1)} KB`;
  return `${(bytes / MB).toFixed(1)} MB`;
}

function isViewable(document: DocumentDto): document is ViewableDocument {
  return document.viewableMime !== null;
}

export function DocumentsPanel({ call, callRaw, entityKind, entityId, onRefusal }: DocumentsPanelProps) {
  const [documents, setDocuments] = useState<DocumentDto[] | null>(null);
  const [viewing, setViewing] = useState<ViewableDocument | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<RecordNotice | null>(null);
  const [picking, setPicking] = useState(false);
  const linkButton = useRef<HTMLButtonElement>(null);
  const recordKey = `${entityKind}-${entityId}`;
  const shownRecord = useRef(recordKey);
  shownRecord.current = recordKey;
  // An upload can finish after the panel has moved to another record.
  const noticeHere = notice?.entityKind === entityKind && notice.entityId === entityId ? notice.text : null;

  const reload = useCallback(
    () =>
      call("list_documents", { kind: entityKind, entityId }).then(
        (listed) => {
          if (shownRecord.current === recordKey) setDocuments(listed);
        },
        (failure) => onRefusal(errorMessage(failure)),
      ),
    [call, entityKind, entityId, recordKey, onRefusal],
  );

  useEffect(() => {
    setDocuments(null);
    setViewing(null);
    setNotice(null);
    setPicking(false);
    void reload();
  }, [reload]);

  const attach = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    const chosen = input.files?.[0];
    if (!chosen) return;
    setBusy(true);
    setNotice(null);
    onRefusal(null);
    try {
      const bytes = new Uint8Array(await chosen.arrayBuffer());
      const attached = await callRaw("attach_document", bytes, {
        entityKind,
        entityId: String(entityId),
        fileName: encodeURIComponent(chosen.name),
        mime: chosen.type || "application/octet-stream",
        byteLength: String(bytes.byteLength),
      });
      setNotice({ entityKind, entityId, text: storedFileNotice(attached) });
      await reload();
    } catch (failure) {
      onRefusal(errorMessage(failure));
    } finally {
      input.value = "";
      setBusy(false);
    }
  };

  const openPicker = () => {
    setNotice(null);
    onRefusal(null);
    setPicking(true);
  };

  const closePicker = () => {
    setPicking(false);
    linkButton.current?.focus();
  };

  const linkExisting = async (documentId: number) => {
    await call("link_document", { documentId, kind: entityKind, entityId });
    if (shownRecord.current === recordKey) closePicker();
    await reload();
  };

  const unlink = async (documentId: number) => {
    setNotice(null);
    onRefusal(null);
    try {
      await call("unlink_document", { documentId, kind: entityKind, entityId });
      setViewing((open) => (open?.id === documentId ? null : open));
      await reload();
    } catch (failure) {
      onRefusal(errorMessage(failure));
    }
  };

  return (
    <section className="documents" aria-label="Documents">
      <label className="documents-attach">
        <span>Attach a file</span>
        <input type="file" disabled={busy} onChange={attach} />
      </label>
      <button
        ref={linkButton}
        type="button"
        className="btn-secondary documents-link-existing"
        aria-expanded={picking}
        disabled={documents === null}
        onClick={picking ? closePicker : openPicker}
      >
        Link existing…
      </button>
      {picking && documents !== null && (
        <DocumentPicker
          key={recordKey}
          call={call}
          alreadyHere={documents}
          onPick={linkExisting}
          onClose={closePicker}
        />
      )}
      {noticeHere !== null && (
        <p className="documents-notice" role="status">
          {noticeHere}
        </p>
      )}
      {documents === null ? (
        <p className="documents-loading">Loading documents…</p>
      ) : documents.length === 0 ? (
        <p className="documents-empty">No documents yet.</p>
      ) : (
        <table className="table documents-table" aria-label="Documents list">
          <thead>
            <tr>
              <th>Name</th>
              <th className="num">Size</th>
              <th>Added</th>
              <th aria-label="Actions" />
            </tr>
          </thead>
          <tbody>
            {documents.map((document) => (
              <tr key={document.id}>
                <td className="documents-name">{document.originalName}</td>
                <td className="num">{formatByteSize(document.size)}</td>
                <td>{document.addedAt}</td>
                <td className="documents-actions">
                  {isViewable(document) ? (
                    <button type="button" className="btn-secondary" onClick={() => setViewing(document)}>
                      View
                    </button>
                  ) : (
                    <span className="documents-not-viewable">not viewable</span>
                  )}
                  <button type="button" className="btn-ghost" onClick={() => void unlink(document.id)}>
                    Unlink
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {viewing && (
        <DocumentViewer
          key={viewing.id}
          call={call}
          document={viewing}
          onClose={() => setViewing(null)}
          onRefusal={onRefusal}
        />
      )}
    </section>
  );
}
