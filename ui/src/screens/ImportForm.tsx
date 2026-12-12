import { useState, type FormEvent } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { recoveryWordsMessage } from "./recoveryWordsMessage";

interface ImportFormProps {
  call: Call;
  onImported: () => void;
  onBack: () => void;
}

type SecretKind = "password" | "words";
type Activity = "idle" | "choosing" | "importing";

function importMessage(kind: SecretKind, failure: unknown): string {
  if (kind === "words") {
    return recoveryWordsMessage(failure);
  }
  return errorKind(failure) === "WrongPassword"
    ? "That password does not open this file. Type the password Rentbook had when the file was made."
    : errorMessage(failure);
}

export function ImportForm({ call, onImported, onBack }: ImportFormProps) {
  const [fileName, setFileName] = useState<string | null>(null);
  const [kind, setKind] = useState<SecretKind>("password");
  const [secret, setSecret] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [activity, setActivity] = useState<Activity>("idle");
  const busy = activity !== "idle";

  const chooseFile = async () => {
    setActivity("choosing");
    try {
      const chosen = await call("choose_import_file");
      if (chosen !== null) {
        setFileName(chosen);
        setError(null);
      }
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setActivity("idle");
    }
  };

  const switchTo = (next: SecretKind) => {
    setKind(next);
    setSecret("");
    setError(null);
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const typed = secret;
    setSecret("");
    setError(null);
    setActivity("importing");
    try {
      if (kind === "password") {
        await call("import_vault_with_password", { password: typed });
      } else {
        await call("import_vault_with_words", { words: typed });
      }
      onImported();
    } catch (failure) {
      setError(importMessage(kind, failure));
      setActivity("idle");
    }
  };

  return (
    <section className="setup" aria-labelledby="import-title">
      <h1 id="import-title">Import an export file</h1>
      <p>
        This brings back the records and documents in a Rentbook export file. You then unlock
        Rentbook with the password it had when the file was made.
      </p>
      <form className="setup-form" onSubmit={submit}>
        <div className="import-file">
          <button type="button" onClick={chooseFile} disabled={busy}>
            {fileName === null ? "Choose a file" : "Choose another file"}
          </button>
          {fileName !== null && <p>Chosen file: {fileName}</p>}
        </div>
        <fieldset className="import-secret-kind" disabled={busy}>
          <legend>Open the file with</legend>
          <label>
            <input
              type="radio"
              name="secret-kind"
              checked={kind === "password"}
              onChange={() => switchTo("password")}
            />
            The password
          </label>
          <label>
            <input
              type="radio"
              name="secret-kind"
              checked={kind === "words"}
              onChange={() => switchTo("words")}
            />
            The 24 recovery words
          </label>
        </fieldset>
        {kind === "password" ? (
          <label>
            Password from when the file was made
            <input
              type="password"
              autoComplete="current-password"
              value={secret}
              onChange={(event) => setSecret(event.target.value)}
              disabled={busy}
            />
          </label>
        ) : (
          <label>
            Recovery words, in order, separated by spaces
            <textarea
              rows={4}
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              value={secret}
              onChange={(event) => setSecret(event.target.value)}
              disabled={busy}
            />
          </label>
        )}
        <button type="submit" disabled={busy || fileName === null || secret === ""}>
          {activity === "importing" ? "Importing…" : "Import"}
        </button>
      </form>
      {activity === "importing" && (
        <p role="status">Do not quit Rentbook until the import finishes.</p>
      )}
      {error && (
        <p className="setup-error" role="alert">
          {error}
        </p>
      )}
      <button type="button" className="link-button" onClick={onBack} disabled={busy}>
        Back to setup
      </button>
    </section>
  );
}
