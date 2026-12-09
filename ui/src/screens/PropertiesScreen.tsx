import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  errorKind,
  errorMessage,
  type AddressDto,
  type ErrorKind,
  type PropertyDto,
  type UnitDto,
  type UnitSpecs,
} from "../ipc/contract";
import type { Call } from "../ipc/invoke";
import { formatAddress } from "./address";
import { AddressForm } from "./AddressForm";

interface PropertiesScreenProps {
  call: Call;
}

type Editing =
  | { kind: "none" }
  | { kind: "address"; propertyId: number }
  | { kind: "newUnit"; propertyId: number }
  | { kind: "unit"; unitId: number };

const NOT_EDITING: Editing = { kind: "none" };

const REFUSALS: Partial<Record<ErrorKind, string>> = {
  DuplicateUnitLabel: "Another unit in this property already has that label. Choose a different one.",
  InvalidBeds: "Beds must be a whole number from 0 to 50.",
  InvalidBaths: "Baths must be a whole number from 0 to 50.",
  InvalidArea: "Area must be a whole number of m² from 1 to 100000.",
  MissingStreet: "Enter the street.",
  MissingCity: "Enter the city.",
  InvalidCountry: "Choose a country from the list.",
};

function refusalText(failure: unknown): string {
  return REFUSALS[errorKind(failure)] ?? errorMessage(failure);
}

export function PropertiesScreen({ call }: PropertiesScreenProps) {
  const [properties, setProperties] = useState<PropertyDto[] | null>(null);
  const [editing, setEditing] = useState<Editing>(NOT_EDITING);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    setProperties(await call("list_properties"));
  }, [call]);

  useEffect(() => {
    reload().catch((failure) => setError(errorMessage(failure)));
  }, [reload]);

  const save = async (change: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await change();
      setEditing(NOT_EDITING);
      await reload();
      return true;
    } catch (failure) {
      setError(refusalText(failure));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const startEditing = (next: Editing) => {
    setError(null);
    setEditing(next);
  };

  return (
    <section className="properties" aria-labelledby="properties-title">
      <h2 id="properties-title">Properties</h2>
      {error && (
        <p className="properties-error" role="alert">
          {error}
        </p>
      )}
      {properties === null ? (
        !error && <p>Loading…</p>
      ) : (
        <>
          {properties.length === 0 && <p>No properties yet.</p>}
          <ul className="properties-list">
            {properties.map((property) => (
              <li key={property.id} className="property">
                {editing.kind === "address" && editing.propertyId === property.id ? (
                  <>
                    <PreservedLines address={property.address} />
                    <AddressForm
                      title="Edit address"
                      initial={property.address}
                      busy={busy}
                      onCancel={() => startEditing(NOT_EDITING)}
                      onSubmit={(address) =>
                        save(() => call("edit_property", { propertyId: property.id, address }))
                      }
                    />
                  </>
                ) : (
                  <div className="property-header">
                    <address>
                      <span>{formatAddress(property.address)}</span>
                      {property.address.needsReview && (
                        <span className="needs-review-badge">Needs review</span>
                      )}
                      <PreservedLines address={property.address} />
                    </address>
                    <button
                      type="button"
                      onClick={() => startEditing({ kind: "address", propertyId: property.id })}
                    >
                      Edit address
                    </button>
                  </div>
                )}
                <ul className="units-list" aria-label={`Units at ${formatAddress(property.address)}`}>
                  {property.units.map((unit) => (
                    <li key={unit.id} className="unit">
                      {editing.kind === "unit" && editing.unitId === unit.id ? (
                        <UnitForm
                          title={`Edit unit ${unit.label}`}
                          initial={unit}
                          busy={busy}
                          onCancel={() => startEditing(NOT_EDITING)}
                          onSubmit={(label, specs) =>
                            save(() => call("edit_unit", { unitId: unit.id, label, specs }))
                          }
                        />
                      ) : (
                        <>
                          <span className="unit-label">{unit.label}</span>
                          <span className="unit-specs">{describeSpecs(unit.specs)}</span>
                          <button
                            type="button"
                            onClick={() => startEditing({ kind: "unit", unitId: unit.id })}
                          >
                            Edit unit {unit.label}
                          </button>
                        </>
                      )}
                    </li>
                  ))}
                </ul>
                {editing.kind === "newUnit" && editing.propertyId === property.id ? (
                  <UnitForm
                    title="Add unit"
                    initial={null}
                    busy={busy}
                    onCancel={() => startEditing(NOT_EDITING)}
                    onSubmit={(label, specs) =>
                      save(() => call("add_unit", { propertyId: property.id, label, specs }))
                    }
                  />
                ) : (
                  <button
                    type="button"
                    onClick={() => startEditing({ kind: "newUnit", propertyId: property.id })}
                  >
                    Add unit
                  </button>
                )}
              </li>
            ))}
          </ul>
          <AddressForm
            title="Add property"
            initial={null}
            busy={busy}
            onSubmit={(address) => save(() => call("add_property", { address }))}
          />
        </>
      )}
    </section>
  );
}

function describeSpecs({ beds, baths, areaSqm, notes }: UnitSpecs): string {
  return [
    beds !== null && `${beds} bed`,
    baths !== null && `${baths} bath`,
    areaSqm !== null && `${areaSqm} m²`,
    notes,
  ]
    .filter(Boolean)
    .join(" · ");
}

function PreservedLines({ address }: { address: AddressDto }) {
  if (!address.needsReview || address.preservedLines.length === 0) {
    return null;
  }
  return (
    <ul className="preserved-lines" aria-label="Old address lines">
      {address.preservedLines.map((line, index) => (
        <li key={index}>{line}</li>
      ))}
    </ul>
  );
}

interface UnitFormProps {
  title: string;
  initial: UnitDto | null;
  busy: boolean;
  onSubmit: (label: string, specs: UnitSpecs) => Promise<boolean>;
  onCancel: () => void;
}

const asText = (value: number | string | null | undefined) =>
  value === null || value === undefined ? "" : String(value);

const asNumber = (text: string) => (text.trim() === "" ? null : Number(text));

function UnitForm({ title, initial, busy, onSubmit, onCancel }: UnitFormProps) {
  const [label, setLabel] = useState(initial?.label ?? "");
  const [beds, setBeds] = useState(asText(initial?.specs.beds));
  const [baths, setBaths] = useState(asText(initial?.specs.baths));
  const [areaSqm, setAreaSqm] = useState(asText(initial?.specs.areaSqm));
  const [notes, setNotes] = useState(asText(initial?.specs.notes));

  const submit = (event: FormEvent) => {
    event.preventDefault();
    void onSubmit(label, {
      beds: asNumber(beds),
      baths: asNumber(baths),
      areaSqm: asNumber(areaSqm),
      notes: notes.trim() === "" ? null : notes,
    });
  };

  return (
    <form className="properties-form" aria-label={title} onSubmit={submit}>
      <label>
        Label
        <input value={label} onChange={(event) => setLabel(event.target.value)} />
      </label>
      <div className="unit-specs-fields">
        <label>
          Beds
          <input
            type="number"
            min={0}
            max={50}
            step={1}
            value={beds}
            onChange={(event) => setBeds(event.target.value)}
          />
        </label>
        <label>
          Baths
          <input
            type="number"
            min={0}
            max={50}
            step={1}
            value={baths}
            onChange={(event) => setBaths(event.target.value)}
          />
        </label>
        <label>
          Area (m²)
          <input
            type="number"
            min={1}
            max={100000}
            step={1}
            value={areaSqm}
            onChange={(event) => setAreaSqm(event.target.value)}
          />
        </label>
      </div>
      <label>
        Notes
        <input value={notes} onChange={(event) => setNotes(event.target.value)} />
      </label>
      <div className="properties-form-actions">
        <button type="submit" disabled={busy}>
          {title}
        </button>
        <button type="button" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
