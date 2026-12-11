import { errorMessage, isCommandError } from "../ipc/contract";

export type FileRefusal =
  | { fileName: string; kind: "too-large" }
  | { fileName: string; kind: "already-stored"; existingDocumentId: number }
  | { fileName: string; kind: "unreadable" }
  | { fileName: string; kind: "refused"; message: string };

export interface BatchReport {
  saved: number;
  refused: FileRefusal[];
}

export function refusalOf(fileName: string, failure: unknown): FileRefusal {
  if (isCommandError(failure)) {
    if (failure.kind === "DocumentTooLarge") return { fileName, kind: "too-large" };
    if (failure.kind === "DocumentAlreadyStored" && failure.existingDocumentId !== undefined) {
      return { fileName, kind: "already-stored", existingDocumentId: failure.existingDocumentId };
    }
  }
  return { fileName, kind: "refused", message: errorMessage(failure) };
}

function reasonText(refusal: FileRefusal): string {
  switch (refusal.kind) {
    case "too-large":
      return "too large";
    case "already-stored":
      return "already stored";
    case "unreadable":
      return "could not be read";
    case "refused":
      return refusal.message;
  }
}

function savedText(saved: number): string {
  return saved === 1 ? "1 file saved" : `${saved} files saved`;
}

interface BatchUploadReportProps {
  report: BatchReport;
  onSeeExisting: (documentId: number) => void;
  onDismiss: () => void;
}

export function BatchUploadReport({ report, onSeeExisting, onDismiss }: BatchUploadReportProps) {
  return (
    <section className="batch-report" aria-label="Upload report">
      <div className="batch-report-head">
        <p className="batch-report-summary">
          {savedText(report.saved)}
          {report.refused.length > 0 && `, ${report.refused.length} refused`}
        </p>
        <button type="button" className="btn-ghost" onClick={onDismiss}>
          Dismiss
        </button>
      </div>
      {report.refused.length > 0 && (
        <ul className="batch-report-list" aria-label="Refused files">
          {report.refused.map((refusal, index) => (
            <li key={index} className="batch-report-row">
              <span className="batch-report-name">{refusal.fileName}</span>
              <span className="batch-report-reason">{reasonText(refusal)}</span>
              {refusal.kind === "already-stored" && (
                <button
                  type="button"
                  className="btn-small ghost"
                  onClick={() => onSeeExisting(refusal.existingDocumentId)}
                >
                  See existing
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
