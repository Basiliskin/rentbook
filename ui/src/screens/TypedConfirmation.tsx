import { useState, type FormEvent } from "react";

export interface ConfirmationWording {
  phrase: string;
  formName: string;
  purpose: string;
  submitLabel: string;
  backLabel: string;
}

interface TypedConfirmationProps {
  wording: ConfirmationWording;
  busy: boolean;
  onConfirm: () => void;
  onBack: () => void;
}

export function TypedConfirmation({ wording, busy, onConfirm, onBack }: TypedConfirmationProps) {
  const [typed, setTyped] = useState("");
  const confirmed = typed === wording.phrase;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (confirmed && !busy) {
      onConfirm();
    }
  };

  return (
    <form className="typed-confirmation" aria-label={wording.formName} onSubmit={submit}>
      <label>
        Type <strong>{wording.phrase}</strong> {wording.purpose}
        <input autoComplete="off" value={typed} onChange={(event) => setTyped(event.target.value)} />
      </label>
      <div className="typed-confirmation-actions">
        <button type="submit" className="btn-small" disabled={busy || !confirmed}>
          {wording.submitLabel}
        </button>
        <button type="button" className="btn-small ghost" onClick={onBack} disabled={busy}>
          {wording.backLabel}
        </button>
      </div>
    </form>
  );
}
