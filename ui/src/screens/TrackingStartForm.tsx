import { useId, useState, type FormEvent } from "react";
import { errorKind, errorMessage, type ErrorKind } from "../ipc/contract";
import { toMinorUnits } from "./money";

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  TrackingStartBeforeTermStart: "The tracking start cannot be before the lease starts. Choose a later date.",
  TrackingStartInFuture: "The tracking start cannot be in the future. Choose today or an earlier date.",
  TrackingStartAlreadySet: "This lease already has a tracking start.",
};

export function trackingStartRefusal(failure: unknown, otherwise: (failure: unknown) => string = errorMessage) {
  return REFUSALS[errorKind(failure)] ?? otherwise(failure);
}

export const OPENING_BALANCE_HINT = "Enter the opening balance as a plain amount such as 500 or 500.50.";

type Side = "owed" | "credit";

export interface TrackingStartValues {
  trackingStart: string;
  amount: string;
  side: Side;
}

export const NO_TRACKING_START: TrackingStartValues = { trackingStart: "", amount: "", side: "owed" };

/** Signed minor units (credit is negative), undefined when the amount is blank, null when it is not a plain amount. */
export function openingBalanceMinor({ amount, side }: TrackingStartValues): number | null | undefined {
  if (amount.trim() === "") {
    return undefined;
  }
  const minor = toMinorUnits(amount);
  if (minor === null) {
    return null;
  }
  return side === "credit" && minor > 0 ? -minor : minor;
}

interface TrackingStartFieldsProps {
  legend: string;
  values: TrackingStartValues;
  onChange: (values: TrackingStartValues) => void;
}

export function TrackingStartFields({ legend, values, onChange }: TrackingStartFieldsProps) {
  const sideName = useId();
  const set = (patch: Partial<TrackingStartValues>) => onChange({ ...values, ...patch });

  return (
    <fieldset className="tracking-start span2">
      <legend>{legend}</legend>
      <label>
        Tracking start
        <input
          type="date"
          value={values.trackingStart}
          onChange={(event) => set({ trackingStart: event.target.value })}
        />
      </label>
      <label>
        Opening balance
        <input inputMode="decimal" value={values.amount} onChange={(event) => set({ amount: event.target.value })} />
      </label>
      <div className="tracking-start-side span2" role="radiogroup" aria-label="Opening balance is">
        {(["owed", "credit"] as const).map((side) => (
          <label key={side}>
            <input
              type="radio"
              name={sideName}
              checked={values.side === side}
              onChange={() => set({ side })}
            />
            {side === "owed" ? "Owed" : "Credit"}
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export interface TrackingStart {
  trackingStart: string;
  openingBalance: number | null;
}

interface TrackingStartFormProps {
  unit: string;
  tenants: string;
  leaseStart: string;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (tracking: TrackingStart) => void;
  onCancel: () => void;
}

export function TrackingStartForm({ unit, tenants, leaseStart, busy, onInvalid, onSubmit, onCancel }: TrackingStartFormProps) {
  const [values, setValues] = useState(NO_TRACKING_START);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const openingBalance = openingBalanceMinor(values);
    if (values.trackingStart === "") {
      onInvalid("Choose the day billing starts for this lease.");
      return;
    }
    if (openingBalance === null) {
      onInvalid(OPENING_BALANCE_HINT);
      return;
    }
    onSubmit({ trackingStart: values.trackingStart, openingBalance: openingBalance ?? null });
  };

  return (
    <form className="slide-over-form" aria-label="Set tracking start" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Tenants</dt>
        <dd>{tenants}</dd>
        <dt>Lease starts</dt>
        <dd>{leaseStart}</dd>
      </dl>
      <TrackingStartFields legend="Billing in Rentbook starts" values={values} onChange={setValues} />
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
