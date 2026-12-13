import { useEffect, useState } from "react";
import { errorMessage, type LeftOutDocumentDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { RestoreForm } from "./RestoreForm";
import { SafetyCopyCard } from "./SafetyCopyCard";
import type { SecretKind } from "./SecretFields";

export type ExportStatus =
  | { kind: "idle" }
  | { kind: "exported"; leftOut: LeftOutDocumentDto[] }
  | { kind: "failed"; message: string };

export type BackupTask = "export" | "restore" | "goBack" | "delete";

export interface BackupFailure {
  task: Exclude<BackupTask, "export">;
  message: string;
}

export interface BackupActions {
  running: BackupTask | null;
  exportStatus: ExportStatus;
  failure: BackupFailure | null;
  restoreFile: string | null;
  onRestoreFileChosen: (fileName: string) => void;
  onExport: () => void;
  onRestore: (kind: SecretKind, secret: string) => void;
  onGoBack: (kind: SecretKind, secret: string) => void;
  onDeleteSafetyCopy: () => Promise<boolean>;
}

type SafetyCopy = { kind: "checking" } | { kind: "kept" } | { kind: "none" } | { kind: "unknown"; message: string };

const RUNNING_NOTES: Record<BackupTask, string> = {
  export:
    "Do not quit Rentbook until the export finishes. Other actions, including locking, wait until then. If you choose to lock meanwhile, you will not see the result of the export.",
  restore: "Do not quit Rentbook until the restore finishes. Other actions, including locking, wait until then.",
  goBack:
    "Do not quit Rentbook until it has gone back to the safety copy. Other actions, including locking, wait until then.",
  delete:
    "Do not quit Rentbook until the safety copy is deleted. Other actions, including locking, wait until then.",
};

interface BackupScreenProps {
  call: Call;
  actions: BackupActions;
}

export function BackupScreen({ call, actions }: BackupScreenProps) {
  const [safetyCopy, setSafetyCopy] = useState<SafetyCopy>({ kind: "checking" });
  const { running, failure } = actions;
  const busy = running !== null;

  useEffect(() => {
    let current = true;
    call("has_safety_copy").then(
      (kept) => current && setSafetyCopy({ kind: kept ? "kept" : "none" }),
      (failed: unknown) => current && setSafetyCopy({ kind: "unknown", message: errorMessage(failed) }),
    );
    return () => {
      current = false;
    };
  }, [call]);

  const deleteSafetyCopy = async () => {
    if (await actions.onDeleteSafetyCopy()) {
      setSafetyCopy({ kind: "none" });
    }
  };

  return (
    <div className="backup-page">
      {running && (
        <p className="backup-busy" role="status">
          {RUNNING_NOTES[running]}
        </p>
      )}
      <section className="card backup" aria-labelledby="backup-title">
        <h2 id="backup-title">Export everything to one file</h2>
        <p className="form-lead">The file holds all your records and documents.</p>
        <p className="form-lead">
          It opens with the password you use now, even if you change your password later, or with your
          24 recovery words.
        </p>
        <button type="button" className="btn-primary backup-export" disabled={busy} onClick={actions.onExport}>
          {running === "export" ? "Exporting…" : "Export"}
        </button>
        <ExportResult status={actions.exportStatus} />
      </section>
      <RestoreForm
        call={call}
        fileName={actions.restoreFile}
        onFileChosen={actions.onRestoreFileChosen}
        running={busy}
        restoring={running === "restore"}
        error={failure?.task === "restore" ? failure.message : null}
        onRestore={actions.onRestore}
      />
      {safetyCopy.kind === "kept" && (
        <SafetyCopyCard
          running={busy}
          goingBack={running === "goBack"}
          error={failure && failure.task !== "restore" ? failure.message : null}
          onGoBack={actions.onGoBack}
          onDelete={deleteSafetyCopy}
        />
      )}
      {safetyCopy.kind === "unknown" && (
        <p className="backup-error" role="alert">
          Rentbook could not check whether it keeps a safety copy: {safetyCopy.message}
        </p>
      )}
    </div>
  );
}

function ExportResult({ status }: { status: ExportStatus }) {
  switch (status.kind) {
    case "idle":
      return null;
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
