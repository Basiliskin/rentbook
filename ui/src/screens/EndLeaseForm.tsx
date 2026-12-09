import { useState, type FormEvent } from "react";
import { errorKind, errorMessage, type ErrorKind } from "../ipc/contract";

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  InvalidTransition: "Only an active lease can be ended. This lease may have changed; reload the page.",
  ActualEndBeforeTermStart: "The end date cannot be before the lease started. Choose a later date.",
};

export function endLeaseRefusal(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

interface EndLeaseFormProps {
  unit: string;
  tenants: string;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (actualEnd: string) => void;
  onCancel: () => void;
}

export function EndLeaseForm({ unit, tenants, busy, onInvalid, onSubmit, onCancel }: EndLeaseFormProps) {
  const [actualEnd, setActualEnd] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (actualEnd === "") {
      onInvalid("Choose the date the lease actually ends.");
      return;
    }
    onSubmit(actualEnd);
  };

  return (
    <form className="slide-over-form" aria-label="End lease" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Tenants</dt>
        <dd>{tenants}</dd>
      </dl>
      <p className="lease-warning span2">Ending a lease can't be undone.</p>
      <label className="span2">
        Actual end date
        <input type="date" value={actualEnd} onChange={(event) => setActualEnd(event.target.value)} />
      </label>
      <div className="leases-form-actions span2">
        <button type="submit" className="btn-primary" disabled={busy}>
          Save
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
