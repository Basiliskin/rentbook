import { useState, type FormEvent } from "react";
import {
  EXPENSE_CATEGORIES,
  type ExpenseCategory,
  type ExpenseInput,
  type ExpenseRowDto,
  type PropertyDto,
  type VendorChoiceDto,
} from "../ipc/contract";
import { formatAddress } from "./address";
import { minorToInput, toMinorUnits } from "./money";

interface ExpenseFormProps {
  title: string;
  initial: ExpenseRowDto | null;
  properties: PropertyDto[];
  vendorChoices: VendorChoiceDto[];
  currency: string;
  busy: boolean;
  onInvalid: (message: string) => void;
  onSubmit: (details: ExpenseInput) => void;
  onCancel: () => void;
}

const textOf = (id: number | null) => (id === null ? "" : String(id));

function chosenId(choices: { id: number }[], value: string): number | null {
  return choices.find((choice) => String(choice.id) === value)?.id ?? null;
}

export function ExpenseForm({
  title,
  initial,
  properties,
  vendorChoices,
  currency,
  busy,
  onInvalid,
  onSubmit,
  onCancel,
}: ExpenseFormProps) {
  const [category, setCategory] = useState<ExpenseCategory>(initial?.category ?? EXPENSE_CATEGORIES[0]);
  const [propertyId, setPropertyId] = useState(initial?.propertyId ?? null);
  const [unitId, setUnitId] = useState(initial?.unitId ?? null);
  const [amount, setAmount] = useState(initial ? minorToInput(initial.amountMinor) : "");
  const [paidOn, setPaidOn] = useState(initial?.paidOn ?? "");
  const [note, setNote] = useState(initial?.note ?? "");
  const [vendorId, setVendorId] = useState(initial?.vendorId ?? null);

  const units = properties.find((property) => property.id === propertyId)?.units ?? [];

  const chooseProperty = (value: string) => {
    setPropertyId(chosenId(properties, value));
    setUnitId(null);
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const amountMinor = toMinorUnits(amount);
    if (amountMinor === null) {
      onInvalid("Enter the amount as a plain number such as 350 or 350.50.");
      return;
    }
    onSubmit({
      category,
      propertyId,
      unitId,
      amountMinor,
      paidOn,
      note: note.trim() === "" ? null : note,
      vendorId,
    });
  };

  return (
    <form className="slide-over-form" aria-label={title} onSubmit={submit}>
      <label>
        Category
        <select value={category} onChange={(event) => setCategory(event.target.value as ExpenseCategory)}>
          {EXPENSE_CATEGORIES.map((name) => (
            <option key={name} value={name}>
              {name}
            </option>
          ))}
        </select>
      </label>
      <label>
        Date paid
        <input type="date" value={paidOn} onChange={(event) => setPaidOn(event.target.value)} />
      </label>
      <label>
        Property
        <select value={textOf(propertyId)} onChange={(event) => chooseProperty(event.target.value)}>
          <option value="">General</option>
          {properties.map((property) => (
            <option key={property.id} value={property.id}>
              {formatAddress(property.address)}
            </option>
          ))}
        </select>
      </label>
      <label>
        Unit
        <select
          value={textOf(unitId)}
          disabled={propertyId === null}
          onChange={(event) => setUnitId(chosenId(units, event.target.value))}
        >
          <option value="">Whole property</option>
          {units.map((unit) => (
            <option key={unit.id} value={unit.id}>
              {unit.label}
            </option>
          ))}
        </select>
      </label>
      <label>
        Vendor
        <select value={textOf(vendorId)} onChange={(event) => setVendorId(chosenId(vendorChoices, event.target.value))}>
          <option value="">No vendor</option>
          {vendorChoices.map((vendor) => (
            <option key={vendor.id} value={vendor.id}>
              {vendor.hidden ? `${vendor.name} (hidden)` : vendor.name}
            </option>
          ))}
        </select>
      </label>
      <label>
        Amount ({currency})
        <input inputMode="decimal" value={amount} onChange={(event) => setAmount(event.target.value)} />
      </label>
      <label className="span2">
        Note
        <textarea rows={3} value={note} onChange={(event) => setNote(event.target.value)} />
      </label>
      <div className="expenses-form-actions span2">
        <button type="submit" className="btn-primary" disabled={busy}>
          Save expense
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
