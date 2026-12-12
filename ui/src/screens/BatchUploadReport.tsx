import { errorMessage, isCommandError, type AttachedDocumentDto } from "../ipc/contract";

export type FileRefusal =
  | { fileName: string; kind: "too-large" }
  | { fileName: string; kind: "already-stored"; existingDocumentId: number }
  | { fileName: string; kind: "unreadable" }
  | { fileName: string; kind: "refused"; message: string };

export interface StoredFile {
  fileName: string;
  storedName: string;
}

export interface BatchReport {
  saved: number;
  linked: StoredFile[];
  alreadyHere: StoredFile[];
  refused: FileRefusal[];
}

export function linkedText(storedName: string): string {
  return `Already stored as ${storedName}, now linked`;
}

export function alreadyHereText(storedName: string): string {
  return `Already on this record as ${storedName}`;
}

/** What to tell the landlord about a file that was not stored anew; null when it was. */
export function storedFileNotice({ outcome, originalName }: AttachedDocumentDto): string | null {
  switch (outcome) {
    case "saved":
      return null;
    case "linked":
      return linkedText(originalName);
    case "alreadyOnRecord":
      return alreadyHereText(originalName);
  }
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

function summaryText({ saved, linked, alreadyHere, refused }: BatchReport): string {
  const parts = [saved === 1 ? "1 file saved" : `${saved} files saved`];
  if (linked.length > 0) parts.push(`${linked.length} already stored and now linked`);
  if (alreadyHere.length > 0) parts.push(`${alreadyHere.length} already on this record`);
  if (refused.length > 0) parts.push(`${refused.length} refused`);
  return parts.join(", ");
}

interface StoredFileListProps {
  label: string;
  files: StoredFile[];
  textOf: (storedName: string) => string;
}

function StoredFileList({ label, files, textOf }: StoredFileListProps) {
  if (files.length === 0) return null;
  return (
    <ul className="batch-report-list" aria-label={label}>
      {files.map((file, index) => (
        <li key={index} className="batch-report-row">
          <span className="batch-report-name">{file.fileName}</span>
          <span className="batch-report-reason">{textOf(file.storedName)}</span>
        </li>
      ))}
    </ul>
  );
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
        <p className="batch-report-summary">{summaryText(report)}</p>
        <button type="button" className="btn-ghost" onClick={onDismiss}>
          Dismiss
        </button>
      </div>
      <StoredFileList label="Linked files" files={report.linked} textOf={linkedText} />
      <StoredFileList label="Files already on this record" files={report.alreadyHere} textOf={alreadyHereText} />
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
