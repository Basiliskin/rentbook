import { useState, type FormEvent } from "react";
import { errorKind, errorMessage } from "../ipc/contract";
import { recoveryWordsMessage } from "./recoveryWordsMessage";
import { SecretFields, type SecretKind } from "./SecretFields";
import { TypedConfirmation } from "./TypedConfirmation";

export function goBackFailureMessage(kind: SecretKind, failure: unknown): string {
  if (kind === "words") {
    return recoveryWordsMessage(failure, "the safety copy");
  }
  return errorKind(failure) === "WrongPassword"
    ? "That password does not open the safety copy. Type the password it last had."
    : errorMessage(failure);
}

const DELETE_WORDING = {
  phrase: "delete the safety copy",
  formName: "Confirm deleting the safety copy",
  purpose: "to delete it for good",
  submitLabel: "Delete",
  backLabel: "Keep it",
};

type Step = "closed" | "secret" | "confirmGoBack" | "confirmDelete";

interface SafetyCopyCardProps {
  running: boolean;
  goingBack: boolean;
  error: string | null;
  onGoBack: (kind: SecretKind, secret: string) => void;
  onDelete: () => void;
}

export function SafetyCopyCard({ running, goingBack, error, onGoBack, onDelete }: SafetyCopyCardProps) {
  const [step, setStep] = useState<Step>("closed");
  const [kind, setKind] = useState<SecretKind>("password");
  const [secret, setSecret] = useState("");

  const close = () => {
    setSecret("");
    setStep("closed");
  };

  const switchTo = (next: SecretKind) => {
    setKind(next);
    setSecret("");
  };

  const goOn = (event: FormEvent) => {
    event.preventDefault();
    if (!running && secret !== "") {
      setStep("confirmGoBack");
    }
  };

  const goBack = () => {
    const typed = secret;
    setSecret("");
    setStep("secret");
    onGoBack(kind, typed);
  };

  const remove = () => {
    close();
    onDelete();
  };

  return (
    <section className="card backup" aria-labelledby="safety-copy-title">
      <h2 id="safety-copy-title">Safety copy</h2>
      <p className="form-lead">Rentbook keeps a safety copy of another set of records, which you can go back to.</p>
      <p className="form-lead">It opens with the password it last had, or with its own 24 recovery words.</p>
      {step === "closed" && (
        <div className="backup-actions">
          <button type="button" className="btn-primary" disabled={running} onClick={() => setStep("secret")}>
            Go back to the safety copy
          </button>
          <button type="button" className="btn-small ghost" disabled={running} onClick={() => setStep("confirmDelete")}>
            Delete the safety copy
          </button>
        </div>
      )}
      {step === "secret" && (
        <form className="backup-form" aria-label="Go back to the safety copy" onSubmit={goOn}>
          <SecretFields
            name="safety-copy-secret-kind"
            legend="Open the safety copy with"
            passwordLabel="The password the safety copy last had"
            kind={kind}
            secret={secret}
            disabled={running}
            onKindChange={switchTo}
            onSecretChange={setSecret}
          />
          <div className="backup-actions">
            <button type="submit" className="btn-primary" disabled={running || secret === ""}>
              {goingBack ? "Going back…" : "Continue"}
            </button>
            <button type="button" className="btn-small ghost" disabled={running} onClick={close}>
              Cancel
            </button>
          </div>
        </form>
      )}
      {step === "confirmGoBack" && (
        <div className="backup-confirm" role="group" aria-label="Confirm going back">
          <p className="backup-warning">
            The records in use now become the safety copy. Afterwards Rentbook locks and opens with the
            safety copy&apos;s {kind === "password" ? "password" : "24 recovery words"}.
          </p>
          <div className="backup-actions">
            <button type="button" className="btn-primary" disabled={running} onClick={goBack}>
              Go back
            </button>
            <button type="button" className="btn-small ghost" disabled={running} onClick={close}>
              Cancel
            </button>
          </div>
        </div>
      )}
      {step === "confirmDelete" && (
        <TypedConfirmation wording={DELETE_WORDING} busy={running} onConfirm={remove} onBack={close} />
      )}
      {error && (
        <p className="backup-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
