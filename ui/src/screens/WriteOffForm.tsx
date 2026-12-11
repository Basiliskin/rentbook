import { useState, type FormEvent } from "react";
import { toMinorUnits } from "./money";

export interface WriteOff {
  leaseId: number;
  amount: number;
  reason: string;
}

interface WriteOffFormProps {
  leaseId: number;
  label: string;
  currency: string;
  busy: boolean;
  onRefusal: (message: string | null) => void;
  onSubmit: (writeOff: WriteOff) => void;
  onCancel: () => void;
}

export function WriteOffForm({ leaseId, label, currency, busy, onRefusal, onSubmit, onCancel }: WriteOffFormProps) {
  const [amount, setAmount] = useState("");
  const [reason, setReason] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const minor = toMinorUnits(amount);
    if (minor === null) {
      onRefusal("Enter the amount as a plain number such as 4500 or 4500.50.");
      return;
    }
    if (reason.trim() === "") {
      onRefusal("Enter a reason for the write-off.");
      return;
    }
    onSubmit({ leaseId, amount: minor, reason });
  };

  return (
    <form className="arrears-write-off" aria-label={`Write off debt for ${label}`} onSubmit={submit}>
      <p className="arrears-write-off-warning">A write-off cannot be undone.</p>
      <label>
        Amount ({currency})
        <input inputMode="decimal" value={amount} onChange={(event) => setAmount(event.target.value)} />
      </label>
      <label className="arrears-write-off-reason">
        Reason
        <input value={reason} onChange={(event) => setReason(event.target.value)} />
      </label>
      <div className="arrears-write-off-actions">
        <button type="submit" className="btn-primary" disabled={busy}>
          Write off
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
