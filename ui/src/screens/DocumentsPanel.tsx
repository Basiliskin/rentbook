import { useCallback, useEffect, useState, type ChangeEvent } from "react";
import { errorMessage, type DocumentDto, type DocumentEntityKind } from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { DocumentViewer } from "./DocumentViewer";

interface DocumentsPanelProps {
  call: Call;
  callRaw: RawCall;
  entityKind: DocumentEntityKind;
  entityId: number;
  onRefusal: (message: string | null) => void;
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
  const [confirmingDelete, setConfirmingDelete] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(
    () =>
      call("list_documents", { kind: entityKind, entityId }).then(setDocuments, (failure) =>
        onRefusal(errorMessage(failure)),
      ),
    [call, entityKind, entityId, onRefusal],
  );

  useEffect(() => {
    setDocuments(null);
    setViewing(null);
    void reload();
  }, [reload]);

  const attach = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    const chosen = input.files?.[0];
    if (!chosen) return;
    setBusy(true);
    onRefusal(null);
    try {
      const bytes = new Uint8Array(await chosen.arrayBuffer());
      await callRaw("attach_document", bytes, {
        entityKind,
        entityId: String(entityId),
        fileName: encodeURIComponent(chosen.name),
        mime: chosen.type || "application/octet-stream",
        byteLength: String(bytes.byteLength),
      });
      await reload();
    } catch (failure) {
      onRefusal(errorMessage(failure));
    } finally {
      input.value = "";
      setBusy(false);
    }
  };

  const remove = async (documentId: number) => {
    setConfirmingDelete(null);
    onRefusal(null);
    if (viewing?.id === documentId) setViewing(null);
    try {
      await call("delete_document", { documentId });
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
                  {confirmingDelete === document.id ? (
                    <span className="documents-confirm" role="group" aria-label="Confirm delete">
                      <span>Delete this file?</span>
                      <button type="button" className="btn-small ghost" onClick={() => void remove(document.id)}>
                        Yes, delete
                      </button>
                      <button type="button" className="btn-ghost" onClick={() => setConfirmingDelete(null)}>
                        Cancel
                      </button>
                    </span>
                  ) : (
                    <>
                      {isViewable(document) ? (
                        <button type="button" className="btn-secondary" onClick={() => setViewing(document)}>
                          View
                        </button>
                      ) : (
                        <span className="documents-not-viewable">not viewable</span>
                      )}
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() => setConfirmingDelete(document.id)}
                      >
                        Delete
                      </button>
                    </>
                  )}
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
