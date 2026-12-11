import { useEffect, useState } from "react";
import { errorMessage, type DocumentDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";

interface DocumentViewerProps {
  call: Call;
  document: DocumentDto & { viewableMime: string };
  onClose: () => void;
  onRefusal: (message: string | null) => void;
}

export function DocumentViewer({ call, document, onClose, onRefusal }: DocumentViewerProps) {
  const [url, setUrl] = useState<string | null>(null);
  const { id, viewableMime } = document;

  useEffect(() => {
    let active = true;
    let created: string | null = null;
    setUrl(null);
    call("view_document", { documentId: id }).then(
      (bytes) => {
        if (!active) return;
        created = URL.createObjectURL(new Blob([bytes], { type: viewableMime }));
        setUrl(created);
      },
      (failure) => active && onRefusal(errorMessage(failure)),
    );
    return () => {
      active = false;
      if (created !== null) URL.revokeObjectURL(created);
    };
  }, [call, id, viewableMime, onRefusal]);

  return (
    <section className="document-viewer" aria-label={`Viewing ${document.originalName}`}>
      <header className="document-viewer-head">
        <span>{document.originalName}</span>
        <button type="button" className="btn-secondary" onClick={onClose}>
          Close
        </button>
      </header>
      {url === null ? (
        <p className="documents-loading">Opening…</p>
      ) : viewableMime.startsWith("image/") ? (
        <img className="document-viewer-frame" src={url} alt={document.originalName} />
      ) : (
        <iframe className="document-viewer-frame" src={url} title={document.originalName} />
      )}
    </section>
  );
}
