import { useId, useState, type FormEvent } from "react";
import { toMinorUnits } from "./money";

export interface Adjustment {
  owesMore: boolean;
  amount: number;
  date: string;
  note: string;
}

const CHOICES = [
  { owesMore: true, title: "Tenant owes more", help: "Adds to what the lease owes." },
  { owesMore: false, title: "Tenant owes less", help: "Lowers what the lease owes." },
];

interface AdjustmentFormProps {
  unit: string;
  tenants: string;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (adjustment: Adjustment) => void;
  onCancel: () => void;
}

export function AdjustmentForm({ unit, tenants, busy, onInvalid, onSubmit, onCancel }: AdjustmentFormProps) {
  const [owesMore, setOwesMore] = useState<boolean | null>(null);
  const [amount, setAmount] = useState("");
  const [date, setDate] = useState("");
  const [note, setNote] = useState("");
  const choiceName = useId();

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (owesMore === null) {
      onInvalid("Choose whether the tenant owes more or owes less.");
      return;
    }
    const minor = toMinorUnits(amount);
    if (minor === null) {
      onInvalid("Enter the amount as a plain number such as 4500 or 4500.50.");
      return;
    }
    if (date === "") {
      onInvalid("Choose the date of the adjustment.");
      return;
    }
    if (note.trim() === "") {
      onInvalid("Write a note saying why the adjustment is made.");
      return;
    }
    onSubmit({ owesMore, amount: minor, date, note });
  };

  return (
    <form className="slide-over-form" aria-label="Add adjustment" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Tenants</dt>
        <dd>{tenants}</dd>
      </dl>
      <fieldset className="choice-cards span2">
        <legend>What does this adjustment do?</legend>
        {CHOICES.map((choice) => (
          <label key={choice.title} className="choice-card">
            <input
              type="radio"
              name={choiceName}
              checked={owesMore === choice.owesMore}
              onChange={() => setOwesMore(choice.owesMore)}
            />
            <span>
              <strong>{choice.title}</strong>
              <small>{choice.help}</small>
            </span>
          </label>
        ))}
      </fieldset>
      <label>
        Amount
        <input inputMode="decimal" value={amount} onChange={(event) => setAmount(event.target.value)} />
      </label>
      <label>
        Date
        <input type="date" value={date} onChange={(event) => setDate(event.target.value)} />
      </label>
      <small className="form-hint span2">
        When the tenant owes more, the date decides the month it counts toward and when it becomes overdue. Payments
        cover older dates first.
      </small>
      <label className="span2">
        Note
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
