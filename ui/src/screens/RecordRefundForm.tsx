import { useState, type FormEvent } from "react";
import { toMinorUnits } from "./money";

export interface DepositRefund {
  amount: number;
  paidOn: string;
  note: string | null;
}

interface RecordRefundFormProps {
  unit: string;
  tenants: string;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (refund: DepositRefund) => void;
  onCancel: () => void;
}

export function RecordRefundForm({ unit, tenants, busy, onInvalid, onSubmit, onCancel }: RecordRefundFormProps) {
  const [amount, setAmount] = useState("");
  const [paidOn, setPaidOn] = useState("");
  const [note, setNote] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const minor = toMinorUnits(amount);
    if (minor === null) {
      onInvalid("Enter the amount as a plain number such as 4500 or 4500.50.");
      return;
    }
    if (paidOn === "") {
      onInvalid("Choose the date the refund was paid back.");
      return;
    }
    onSubmit({ amount: minor, paidOn, note: note.trim() === "" ? null : note });
  };

  return (
    <form className="slide-over-form" aria-label="Record refund" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Tenants</dt>
        <dd>{tenants}</dd>
      </dl>
      <label>
        Amount
        <input inputMode="decimal" value={amount} onChange={(event) => setAmount(event.target.value)} />
      </label>
      <label>
        Date paid back
        <input type="date" value={paidOn} onChange={(event) => setPaidOn(event.target.value)} />
      </label>
      <label className="span2">
        Note (optional)
        <textarea rows={3} value={note} onChange={(event) => setNote(event.target.value)} />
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
