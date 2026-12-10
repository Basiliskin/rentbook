import { useRef, useState, type FormEvent } from "react";
import { errorKind, errorMessage, type ErrorKind, type PaymentSplitDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { formatMinor, toMinorUnits } from "./money";

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  LeaseNeedsTrackingStart: "Set the tracking start for this lease before recording a payment.",
  PaymentBeforeTrackingStart:
    "The payment date is before billing for this lease starts in Rentbook. Choose a later date.",
  NonPositivePayment: "The payment amount must be more than zero.",
  LeaseNotBilledYet: "Payments can only be recorded once the lease has started.",
};

export function recordPaymentRefusal(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

export interface Payment {
  amount: number;
  date: string;
  paidBy: string | null;
}

interface Values {
  amount: string;
  date: string;
  paidBy: string;
}

const EMPTY: Values = { amount: "", date: "", paidBy: "" };

interface RecordPaymentFormProps {
  call: Call;
  leaseId: number;
  currency: string;
  unit: string;
  tenants: string;
  busy: boolean;
  onRefusal: (message: string | null) => void;
  onSubmit: (payment: Payment) => void;
  onCancel: () => void;
}

export function RecordPaymentForm({
  call,
  leaseId,
  currency,
  unit,
  tenants,
  busy,
  onRefusal,
  onSubmit,
  onCancel,
}: RecordPaymentFormProps) {
  const [values, setValues] = useState(EMPTY);
  const [preview, setPreview] = useState<PaymentSplitDto | null>(null);
  const [previewing, setPreviewing] = useState(false);
  const edits = useRef(0);

  const set = (patch: Partial<Values>) => {
    edits.current += 1;
    setPreview(null);
    setValues((current) => ({ ...current, ...patch }));
  };

  const payment = (): Payment | null => {
    const amount = toMinorUnits(values.amount);
    if (amount === null) {
      onRefusal("Enter the amount as a plain number such as 4500 or 4500.50.");
      return null;
    }
    if (values.date === "") {
      onRefusal("Choose the date the payment was received.");
      return null;
    }
    const paidBy = values.paidBy.trim();
    return { amount, date: values.date, paidBy: paidBy === "" ? null : paidBy };
  };

  const showPreview = async () => {
    const typed = payment();
    if (!typed) return;
    const asOf = edits.current;
    onRefusal(null);
    setPreview(null);
    setPreviewing(true);
    try {
      const split = await call("preview_payment", { leaseId, amount: typed.amount, date: typed.date });
      if (edits.current === asOf) setPreview(split);
    } catch (failure) {
      onRefusal(recordPaymentRefusal(failure));
    } finally {
      setPreviewing(false);
    }
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const typed = payment();
    if (typed) onSubmit(typed);
  };

  const locked = busy || previewing;

  return (
    <form className="slide-over-form" aria-label="Record payment" onSubmit={submit}>
      <dl className="lease-summary span2">
        <dt>Unit</dt>
        <dd>{unit}</dd>
        <dt>Tenants</dt>
        <dd>{tenants}</dd>
      </dl>
      <label>
        Amount
        <input inputMode="decimal" value={values.amount} onChange={(event) => set({ amount: event.target.value })} />
      </label>
      <label>
        Date
        <input type="date" value={values.date} onChange={(event) => set({ date: event.target.value })} />
      </label>
      <label className="span2">
        Paid by (optional)
        <input value={values.paidBy} onChange={(event) => set({ paidBy: event.target.value })} />
      </label>
      {preview && <PaymentPreview split={preview} currency={currency} />}
      <div className="leases-form-actions span2">
        <button type="submit" className="btn-primary" disabled={locked}>
          Save
        </button>
        <button type="button" className="btn-secondary" onClick={showPreview} disabled={locked}>
          Preview allocation
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}

function PaymentPreview({ split, currency }: { split: PaymentSplitDto; currency: string }) {
  return (
    <section className="payment-preview span2" aria-label="Payment allocation">
      <h3 className="payment-preview-title">This payment settles</h3>
      {split.allocations.length === 0 ? (
        <p className="payment-preview-none">No open charges.</p>
      ) : (
        <ul className="payment-preview-rows">
          {split.allocations.map((allocation) => (
            <li key={allocation.chargeId} className="payment-preview-row">
              <span>{allocation.period ?? "Opening balance"}</span>
              <span className="num">{formatMinor(allocation.amount, currency)}</span>
            </li>
          ))}
        </ul>
      )}
      <p className="payment-preview-row payment-preview-credit">
        <span>Left as credit</span>
        <span className="num">{formatMinor(split.credit, currency)}</span>
      </p>
    </section>
  );
}
