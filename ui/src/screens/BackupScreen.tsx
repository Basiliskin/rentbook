import type { LeftOutDocumentDto } from "../ipc/contract";

export type ExportStatus =
  | { kind: "idle" }
  | { kind: "running" }
  | { kind: "exported"; leftOut: LeftOutDocumentDto[] }
  | { kind: "failed"; message: string };

interface BackupScreenProps {
  status: ExportStatus;
  onExport: () => void;
}

export function BackupScreen({ status, onExport }: BackupScreenProps) {
  const running = status.kind === "running";
  return (
    <section className="card backup" aria-labelledby="backup-title">
      <h2 id="backup-title">Export everything to one file</h2>
      <p className="form-lead">The file holds all your records and documents.</p>
      <p className="form-lead">
        It opens with the password you use now, even if you change your password later, or with your
        24 recovery words.
      </p>
      <button type="button" className="btn-primary backup-export" disabled={running} onClick={onExport}>
        {running ? "Exporting…" : "Export"}
      </button>
      <ExportResult status={status} />
    </section>
  );
}

function ExportResult({ status }: { status: ExportStatus }) {
  switch (status.kind) {
    case "idle":
      return null;
    case "running":
      return (
        <p className="backup-busy" role="status">
          Do not quit Rentbook until the export finishes. Other actions, including locking, wait
          until then. If you choose to lock meanwhile, you will not see the result of the export.
        </p>
      );
    case "failed":
      return (
        <p className="backup-error" role="alert">
          {status.message}
        </p>
      );
    case "exported":
      return status.leftOut.length === 0 ? (
        <p className="form-note" role="status">
          Export finished. All your records and documents are in the file.
        </p>
      ) : (
        <LeftOutWarning documents={status.leftOut} />
      );
  }
}

function LeftOutWarning({ documents }: { documents: LeftOutDocumentDto[] }) {
  return (
    <div className="backup-warning" role="alert">
      <p>
        <strong>The file was saved, but it is incomplete.</strong>{" "}
        {documents.length === 1
          ? "It does not hold this document, because its stored file is missing or damaged:"
          : `It does not hold these ${documents.length} documents, because their stored files are missing or damaged:`}
      </p>
      <ul aria-label="Left-out documents">
        {documents.map((document) => (
          <li key={document.id}>
            {document.originalName} <small>Added {document.addedAt}</small>
          </li>
        ))}
      </ul>
    </div>
  );
}
