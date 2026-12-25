import { useState, type FormEvent } from "react";
import { errorKind, errorMessage, type ErrorKind } from "../ipc/contract";

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  Validation: "The notice period must be at least one day and keep the Notice Deadline inside the lease term.",
  InvalidTransition: "The notice period of an ended or cancelled lease cannot be set.",
};

export function setNoticePeriodRefusal(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

export const NOTICE_DAYS_HINT = "Enter the notice period as a whole number of days, such as 60.";

/** A typed notice period: whole days, `null` when left empty, `undefined` when it is not a whole number. */
export function parseNoticeDays(text: string): number | null | undefined {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  return /^\d+$/.test(trimmed) ? Number(trimmed) : undefined;
}

export const noticeDaysInput = (noticeDays: number | null) => (noticeDays === null ? "" : String(noticeDays));

interface SetNoticePeriodFormProps {
  unit: string;
  tenants: string;
  noticeDays: number | null;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (noticeDays: number | null) => void;
  onCancel: () => void;
}

export function SetNoticePeriodForm({
  unit,
  tenants,
  noticeDays,
  busy,
  onInvalid,
  onSubmit,
  onCancel,
}: SetNoticePeriodFormProps) {
  const [days, setDays] = useState(noticeDaysInput(noticeDays));

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const parsed = parseNoticeDays(days);
    if (parsed === undefined) {
      onInvalid(NOTICE_DAYS_HINT);
      return;
    }
    onSubmit(parsed);
  };

  return (
    <form className="slide-over-form" aria-label="Set notice period" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Tenants</dt>
        <dd>{tenants}</dd>
      </dl>
      <label className="span2">
        Notice period (days)
        <input inputMode="numeric" value={days} onChange={(event) => setDays(event.target.value)} />
      </label>
      <small className="form-hint span2">Leave empty to remove the notice period.</small>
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
