import { useState, type FormEvent } from "react";
import { toMinorUnits } from "./money";

export interface DepositReceived {
  amount: number;
  receivedOn: string;
}

interface RecordDepositFormProps {
  unit: string;
  tenants: string;
  busy: boolean;
  onInvalid: (message: string | null) => void;
  onSubmit: (received: DepositReceived) => void;
  onCancel: () => void;
}

export function RecordDepositForm({ unit, tenants, busy, onInvalid, onSubmit, onCancel }: RecordDepositFormProps) {
  const [amount, setAmount] = useState("");
  const [receivedOn, setReceivedOn] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const minor = toMinorUnits(amount);
    if (minor === null) {
      onInvalid("Enter the amount as a plain number such as 4500 or 4500.50.");
      return;
    }
    if (receivedOn === "") {
      onInvalid("Choose the date the deposit was received.");
      return;
    }
    onSubmit({ amount: minor, receivedOn });
  };

  return (
    <form className="slide-over-form" aria-label="Record deposit received" onSubmit={submit}>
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
        Date received
        <input type="date" value={receivedOn} onChange={(event) => setReceivedOn(event.target.value)} />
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
