import { useId, useState, type FormEvent } from "react";
import { errorKind, errorMessage, type ErrorKind } from "../ipc/contract";
import { formatDay } from "./leaseDisplay";
import { toMinorUnits } from "./money";

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  TrackingStartBeforeTermStart: "The tracking start cannot be before the lease starts. Choose a later date.",
  TrackingStartInFuture: "The tracking start cannot be in the future. Choose today or an earlier date.",
  TrackingStartAlreadySet: "This lease already has a tracking start.",
};

export function trackingStartRefusal(failure: unknown, otherwise: (failure: unknown) => string = errorMessage) {
  return REFUSALS[errorKind(failure)] ?? otherwise(failure);
}

export const OPENING_BALANCE_HINT = "Enter how much as a plain amount such as 500 or 500.50.";

export type BalanceSide = "square" | "owed" | "credit";

export interface OpeningBalanceValues {
  side: BalanceSide;
  amount: string;
}

export const ALL_SQUARE: OpeningBalanceValues = { side: "square", amount: "" };

/** Signed minor units (what the tenants owed is positive, what they had paid ahead negative), or null when the amount is not a plain one. */
export function openingBalanceMinor({ side, amount }: OpeningBalanceValues): number | null {
  if (side === "square") return 0;
  const minor = toMinorUnits(amount);
  if (minor === null) return null;
  return side === "credit" ? -minor : minor;
}

const SIDES: [BalanceSide, string, string][] = [
  ["square", "Were all square", "Nothing was owed either way."],
  ["owed", "Owed me money", "Unpaid rent from before. Rentbook shows it as arrears."],
  ["credit", "Had paid ahead", "They had paid more than was due. Rentbook uses it for the next rent."],
];

interface OpeningBalanceFieldsProps {
  /** The day the balance is as of, already formatted for reading. */
  asOf: string;
  currency?: string;
  values: OpeningBalanceValues;
  onChange: (values: OpeningBalanceValues) => void;
}

/** Asks where the money stood with the tenants on the day Rentbook's records begin, in plain words. */
export function OpeningBalanceFields({ asOf, currency, values, onChange }: OpeningBalanceFieldsProps) {
  const name = useId();
  const amountId = useId();
  const unit = currency ? ` (${currency})` : "";
  return (
    <>
      <fieldset className="choice-cards">
        <legend>On {asOf}, the tenants…</legend>
        {SIDES.map(([side, title, help]) => (
          <label key={side} className="choice-card">
            <input
              type="radio"
              name={name}
              checked={values.side === side}
              onChange={() => onChange({ ...values, side })}
            />
            <span>
              <strong>{title}</strong>
              <small>{help}</small>
            </span>
          </label>
        ))}
      </fieldset>
      {values.side !== "square" && (
        <div className="form-field">
          <label htmlFor={amountId}>
            {values.side === "owed" ? "How much did they owe?" : "How much had they paid ahead?"}
          </label>
          <div className="input-affix">
            <input
              id={amountId}
              inputMode="decimal"
              value={values.amount}
              onChange={(event) => onChange({ ...values, amount: event.target.value })}
            />
            {unit && <span aria-hidden="true">{currency}</span>}
          </div>
        </div>
      )}
    </>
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
  const [trackingStart, setTrackingStart] = useState("");
  const [balance, setBalance] = useState(ALL_SQUARE);
  const dateId = useId();

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const openingBalance = openingBalanceMinor(balance);
    if (trackingStart === "") {
      onInvalid("Choose the day billing starts for this lease.");
      return;
    }
    if (openingBalance === null) {
      onInvalid(OPENING_BALANCE_HINT);
      return;
    }
    onSubmit({ trackingStart, openingBalance });
  };

  return (
    <form className="slide-over-form" aria-label="Set tracking start" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Tenants</dt>
        <dd>{tenants}</dd>
        <dt>Lease starts</dt>
        <dd>{formatDay(leaseStart)}</dd>
      </dl>
      <div className="form-field span2">
        <label htmlFor={dateId}>Rentbook's records begin on</label>
        <input id={dateId} type="date" value={trackingStart} onChange={(event) => setTrackingStart(event.target.value)} />
        <small className="form-hint">
          Any day from the lease start up to today. Rentbook bills each month from then on.
        </small>
      </div>
      <div className="span2 tracking-balance">
        <OpeningBalanceFields
          asOf={trackingStart ? formatDay(trackingStart) : "that day"}
          values={balance}
          onChange={setBalance}
        />
      </div>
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
