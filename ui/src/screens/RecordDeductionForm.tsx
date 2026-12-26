import { useId, useRef, useState, type FormEvent } from "react";
import type { DeductionKind, DepositEvidenceDto } from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { DocumentPicker } from "./DocumentPicker";
import { toMinorUnits } from "./money";

export interface DepositDeduction {
  kind: DeductionKind;
  amount: number;
  deductedOn: string;
  note: string | null;
  documentIds: number[];
}

export const DEDUCTION_LABELS: Record<DeductionKind, string> = {
  UnpaidRent: "Unpaid rent",
  Damage: "Damage",
  Cleaning: "Cleaning",
  Other: "Other",
};

const KINDS = Object.keys(DEDUCTION_LABELS) as DeductionKind[];

interface RecordDeductionFormProps {
  call: Call;
  unit: string;
  tenants: string;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (deduction: DepositDeduction) => void;
  onCancel: () => void;
}

export function RecordDeductionForm({
  call,
  unit,
  tenants,
  busy,
  onInvalid,
  onSubmit,
  onCancel,
}: RecordDeductionFormProps) {
  const [kind, setKind] = useState<DeductionKind | null>(null);
  const [amount, setAmount] = useState("");
  const [deductedOn, setDeductedOn] = useState("");
  const [note, setNote] = useState("");
  const [evidence, setEvidence] = useState<DepositEvidenceDto[]>([]);
  const [picking, setPicking] = useState(false);
  const addButton = useRef<HTMLButtonElement>(null);
  const formId = useId();
  const kindName = useId();
  const evidenceTitleId = useId();
  const needsEvidence = kind !== null && kind !== "UnpaidRent";

  const chooseKind = (chosen: DeductionKind) => {
    setKind(chosen);
    if (chosen === "UnpaidRent") {
      setEvidence([]);
      setPicking(false);
    }
  };

  const closePicker = () => {
    setPicking(false);
    addButton.current?.focus();
  };

  const pick = async (id: number, name: string) => {
    setEvidence((picked) => (picked.some((document) => document.id === id) ? picked : [...picked, { id, name }]));
    closePicker();
  };

  const remove = (id: number) => {
    setEvidence((picked) => picked.filter((document) => document.id !== id));
    addButton.current?.focus();
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (kind === null) {
      onInvalid("Choose what the deduction is for.");
      return;
    }
    const minor = toMinorUnits(amount);
    if (minor === null) {
      onInvalid("Enter the amount as a plain number such as 4500 or 4500.50.");
      return;
    }
    if (deductedOn === "") {
      onInvalid("Choose the date of the deduction.");
      return;
    }
    if (needsEvidence && evidence.length === 0) {
      onInvalid("Add at least one document as evidence.");
      return;
    }
    onSubmit({
      kind,
      amount: minor,
      deductedOn,
      note: note.trim() === "" ? null : note,
      documentIds: evidence.map((document) => document.id),
    });
  };

  // The picker stays outside the form, so Enter in its search box cannot save the deduction.
  return (
    <>
      <form id={formId} className="slide-over-form" aria-label="Record deduction" onSubmit={submit}>
        <dl className="lease-summary span2">
          <dt>Unit</dt>
          <dd>{unit}</dd>
          <dt>Tenants</dt>
          <dd>{tenants}</dd>
        </dl>
        <fieldset className="choice-cards span2">
          <legend>What is the deduction for?</legend>
          {KINDS.map((choice) => (
            <label key={choice} className="choice-card">
              <input type="radio" name={kindName} checked={kind === choice} onChange={() => chooseKind(choice)} />
              <span>
                <strong>{DEDUCTION_LABELS[choice]}</strong>
              </span>
            </label>
          ))}
        </fieldset>
        {kind === "UnpaidRent" && (
          <small className="form-hint span2">The amount pays the lease's unpaid rent, oldest first.</small>
        )}
        <label>
          Amount
          <input inputMode="decimal" value={amount} onChange={(event) => setAmount(event.target.value)} />
        </label>
        <label>
          Date of deduction
          <input type="date" value={deductedOn} onChange={(event) => setDeductedOn(event.target.value)} />
        </label>
        <label className="span2">
          Note (optional)
          <textarea rows={3} value={note} onChange={(event) => setNote(event.target.value)} />
        </label>
      </form>
      {needsEvidence && (
        <section className="deduction-evidence" aria-labelledby={evidenceTitleId}>
          <h3 id={evidenceTitleId}>Evidence</h3>
          <small className="form-hint">
            At least one document that is already stored. To add a new file, upload it on the Documents page first.
          </small>
          {evidence.length > 0 && (
            <ul className="deduction-evidence-list" aria-label="Chosen evidence">
              {evidence.map((document) => (
                <li key={document.id}>
                  <span>{document.name}</span>
                  <button
                    type="button"
                    className="btn-ghost"
                    aria-label={`Remove ${document.name}`}
                    onClick={() => remove(document.id)}
                  >
                    Remove
                  </button>
                </li>
              ))}
            </ul>
          )}
          <button
            ref={addButton}
            type="button"
            className="btn-secondary btn-compact"
            aria-expanded={picking}
            onClick={picking ? closePicker : () => setPicking(true)}
          >
            Add evidence…
          </button>
          {picking && (
            <DocumentPicker
              call={call}
              label="Choose evidence"
              alreadyHere={evidence}
              onPick={pick}
              onClose={closePicker}
            />
          )}
        </section>
      )}
      <div className="leases-form-actions deduction-actions">
        <button type="submit" form={formId} className="btn-primary" disabled={busy}>
          Save
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </>
  );
}
