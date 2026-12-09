import { useState, type FormEvent } from "react";
import { errorKind, errorMessage, type ErrorKind } from "../ipc/contract";
import { formatMinor, toMinorUnits } from "./money";

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  InvalidTransition: "The rent of an ended or cancelled lease cannot be changed.",
  RetroactiveRentChange: "Rent for that month has already been charged. Choose a later month.",
  RentChangeNotAfterLatest:
    "The new rent must start after the month of the latest rent change. Choose a later month.",
};

export function changeRentRefusal(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

export interface RentChange {
  effectiveFrom: string;
  amountMinor: number;
}

interface ChangeRentFormProps {
  unit: string;
  tenants: string;
  currentRent: number;
  currency: string;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (change: RentChange) => void;
  onCancel: () => void;
}

export function ChangeRentForm({
  unit,
  tenants,
  currentRent,
  currency,
  busy,
  onInvalid,
  onSubmit,
  onCancel,
}: ChangeRentFormProps) {
  const [effectiveFrom, setEffectiveFrom] = useState("");
  const [amount, setAmount] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const amountMinor = toMinorUnits(amount);
    if (effectiveFrom === "") {
      onInvalid("Choose the month the new rent starts.");
      return;
    }
    if (amountMinor === null) {
      onInvalid("Enter the rent as a plain amount such as 4500 or 4500.50.");
      return;
    }
    onSubmit({ effectiveFrom, amountMinor });
  };

  return (
    <form className="slide-over-form" aria-label="Change rent" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Tenants</dt>
        <dd>{tenants}</dd>
        <dt>Current rent</dt>
        <dd>{formatMinor(currentRent, currency)}</dd>
      </dl>
      <label>
        Starting month
        <input type="month" value={effectiveFrom} onChange={(event) => setEffectiveFrom(event.target.value)} />
      </label>
      <label>
        New monthly rent ({currency})
        <input inputMode="decimal" value={amount} onChange={(event) => setAmount(event.target.value)} />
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
