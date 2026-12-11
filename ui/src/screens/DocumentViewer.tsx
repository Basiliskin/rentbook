import type { DocumentDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { useDocumentBlobUrl } from "./useDocumentBlobUrl";

interface DocumentViewerProps {
  call: Call;
  document: DocumentDto & { viewableMime: string };
  onClose: () => void;
  onRefusal: (message: string | null) => void;
}

export function DocumentViewer({ call, document, onClose, onRefusal }: DocumentViewerProps) {
  const { id, viewableMime } = document;
  const url = useDocumentBlobUrl(call, id, viewableMime, { onFailure: onRefusal });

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
