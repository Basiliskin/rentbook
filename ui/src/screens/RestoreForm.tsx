import { useState, type FormEvent } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { recoveryWordsMessage } from "./recoveryWordsMessage";
import { SecretFields, type SecretKind } from "./SecretFields";
import { TypedConfirmation } from "./TypedConfirmation";

export function restoreFailureMessage(kind: SecretKind, failure: unknown): string {
  if (kind === "words") {
    return recoveryWordsMessage(failure, "the chosen file");
  }
  return errorKind(failure) === "WrongPassword"
    ? "That password does not open the chosen file. Type the password Rentbook had when the file was made."
    : errorMessage(failure);
}

const RESTORE_WORDING = {
  phrase: "replace my records",
  formName: "Confirm the restore",
  purpose: "to replace your records with this file",
  submitLabel: "Restore",
  backLabel: "Cancel",
};

interface RestoreFormProps {
  call: Call;
  fileName: string | null;
  onFileChosen: (fileName: string) => void;
  running: boolean;
  restoring: boolean;
  error: string | null;
  onRestore: (kind: SecretKind, secret: string) => void;
}

export function RestoreForm({ call, fileName, onFileChosen, running, restoring, error, onRestore }: RestoreFormProps) {
  const [kind, setKind] = useState<SecretKind>("password");
  const [secret, setSecret] = useState("");
  const [confirming, setConfirming] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const [chooseError, setChooseError] = useState<string | null>(null);
  const busy = running || choosing;

  const chooseFile = async () => {
    setChoosing(true);
    setChooseError(null);
    try {
      const chosen = await call("choose_import_file");
      if (chosen !== null) {
        onFileChosen(chosen);
      }
    } catch (failure) {
      setChooseError(errorMessage(failure));
    } finally {
      setChoosing(false);
    }
  };

  const switchTo = (next: SecretKind) => {
    setKind(next);
    setSecret("");
  };

  const goOn = (event: FormEvent) => {
    event.preventDefault();
    if (!busy && fileName !== null && secret !== "") {
      setConfirming(true);
    }
  };

  const backToSecret = () => {
    setSecret("");
    setConfirming(false);
  };

  const restore = () => {
    const typed = secret;
    backToSecret();
    onRestore(kind, typed);
  };

  const shownError = chooseError ?? error;

  return (
    <section className="card backup" aria-labelledby="restore-title">
      <h2 id="restore-title">Restore from an export file</h2>
      <p className="form-lead">
        A restore replaces everything in Rentbook with the records and documents in an export file.
      </p>
      {confirming && fileName !== null ? (
        <div className="backup-confirm">
          <div className="backup-warning">
            <p>
              <strong>Everything in Rentbook now is replaced by {fileName}.</strong> Rentbook keeps the
              records it replaces as its safety copy, and an earlier safety copy is deleted.
            </p>
            <p>
              Afterwards Rentbook locks and opens with{" "}
              {kind === "password"
                ? "the password Rentbook had when the file was made."
                : "the 24 recovery words you typed."}
            </p>
          </div>
          <TypedConfirmation wording={RESTORE_WORDING} busy={busy} onConfirm={restore} onBack={backToSecret} />
        </div>
      ) : (
        <form className="backup-form" aria-label="Restore from an export file" onSubmit={goOn}>
          <div className="backup-file">
            <button type="button" onClick={chooseFile} disabled={busy}>
              {fileName === null ? "Choose a file" : "Choose another file"}
            </button>
            {fileName !== null && <p>Chosen file: {fileName}</p>}
          </div>
          <SecretFields
            name="restore-secret-kind"
            legend="Open the file with"
            passwordLabel="Password from when the file was made"
            kind={kind}
            secret={secret}
            disabled={busy}
            onKindChange={switchTo}
            onSecretChange={setSecret}
          />
          <button type="submit" className="btn-primary" disabled={busy || fileName === null || secret === ""}>
            {restoring ? "Restoring…" : "Continue"}
          </button>
        </form>
      )}
      {shownError && (
        <p className="backup-error" role="alert">
          {shownError}
        </p>
      )}
    </section>
  );
}
