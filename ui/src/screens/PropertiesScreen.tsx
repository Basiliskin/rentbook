import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  errorKind,
  errorMessage,
  type AddressDto,
  type ErrorKind,
  type LeaseRowDto,
  type PropertyDto,
  type TenantDto,
  type UnitDto,
  type UnitSpecs,
} from "../ipc/contract";
import type { Call, RawCall } from "../ipc/invoke";
import { formatAddress } from "./address";
import { AddressForm } from "./AddressForm";
import { DocumentsPanel } from "./DocumentsPanel";
import { tenantNames, unitStatus } from "./leaseDisplay";
import { formatMinor } from "./money";
import { SlideOver } from "./SlideOver";

interface PropertiesScreenProps {
  call: Call;
  callRaw: RawCall;
  openRequest?: number;
  openPropertyId?: number;
}

type Panel =
  | { kind: "addProperty" }
  | { kind: "editAddress"; propertyId: number }
  | { kind: "addUnit"; propertyId: number }
  | { kind: "editUnit"; propertyId: number; unitId: number }
  | { kind: "documents"; entityKind: "property" | "unit"; entityId: number };

interface Records {
  properties: PropertyDto[];
  tenants: TenantDto[];
  leases: LeaseRowDto[];
}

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

export function PropertiesScreen({ call, callRaw, openRequest = 0, openPropertyId }: PropertiesScreenProps) {
  const [records, setRecords] = useState<Records | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel | null>(
    openPropertyId != null ? { kind: "editAddress", propertyId: openPropertyId } : null,
  );
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    const [properties, tenants, leases] = await Promise.all([
      call("list_properties"),
      call("list_tenants"),
      call("list_leases"),
    ]);
    setRecords({ properties, tenants, leases });
    setPanel((current) =>
      current?.kind === "editAddress" && !properties.some((property) => property.id === current.propertyId)
        ? null
        : current,
    );
  }, [call]);

  useEffect(() => {
    reload().catch((failure) => setLoadError(errorMessage(failure)));
  }, [reload]);

  const openPanel = useCallback((next: Panel) => {
    setRefusal(null);
    setPanel(next);
  }, []);

  useEffect(() => {
    if (openRequest > 0) openPanel({ kind: "addProperty" });
  }, [openRequest, openPanel]);

  const closePanel = () => {
    setRefusal(null);
    setPanel(null);
  };

  const save = async (change: () => Promise<unknown>) => {
    setBusy(true);
    setRefusal(null);
    try {
      await change();
    } catch (failure) {
      setRefusal(refusalText(failure));
      setBusy(false);
      return false;
    }
    setPanel(null);
    setBusy(false);
    await reload().catch((failure) => setLoadError(errorMessage(failure)));
    return true;
  };

  return (
    <section className="properties" aria-labelledby="properties-title">
      <h2 id="properties-title" className="properties-title">
        Properties
      </h2>
      {loadError && (
        <p className="properties-error" role="alert">
          {loadError}
        </p>
      )}
      {records === null ? (
        !loadError && <p>Loading…</p>
      ) : (
        <>
          {records.properties.length === 0 && <p>No properties yet.</p>}
          {records.properties.map((property) => (
            <PropertyCard
              key={property.id}
              property={property}
              records={records}
              onOpen={openPanel}
            />
          ))}
        </>
      )}
      {panel && (
        <PanelContent
          panel={panel}
          properties={records?.properties ?? []}
          call={call}
          callRaw={callRaw}
          busy={busy}
          refusal={refusal}
          onRefusal={setRefusal}
          onSave={save}
          onClose={closePanel}
        />
      )}
    </section>
  );
}

interface PropertyCardProps {
  property: PropertyDto;
  records: Records;
  onOpen: (panel: Panel) => void;
}

function PropertyCard({ property, records, onOpen }: PropertyCardProps) {
  const address = formatAddress(property.address);
  return (
    <section className="card property-card">
      <div className="property-card-head">
        <div>
          <h3>{address}</h3>
          {property.address.needsReview && <p className="property-review">Needs review</p>}
        </div>
        <div className="property-card-actions">
          <button
            type="button"
            className="btn-secondary"
            onClick={() => onOpen({ kind: "editAddress", propertyId: property.id })}
          >
            {property.address.needsReview ? "Fix address" : "Edit"}
          </button>
          <button
            type="button"
            className="btn-secondary"
            onClick={() => onOpen({ kind: "addUnit", propertyId: property.id })}
          >
            + Add unit
          </button>
          <button
            type="button"
            className="btn-secondary"
            aria-label={`Documents for ${address}`}
            onClick={() => onOpen({ kind: "documents", entityKind: "property", entityId: property.id })}
          >
            Documents
          </button>
        </div>
      </div>
      {property.units.length === 0 ? (
        <p className="property-no-units">No units yet.</p>
      ) : (
        <table className="table" aria-label={`Units at ${address}`}>
          <thead>
            <tr>
              <th>Unit</th>
              <th>Specs</th>
              <th>Tenant</th>
              <th className="num">Rent</th>
              <th>Status</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {property.units.map((unit) => (
              <UnitRow
                key={unit.id}
                unit={unit}
                records={records}
                onEdit={() => onOpen({ kind: "editUnit", propertyId: property.id, unitId: unit.id })}
                onDocuments={() => onOpen({ kind: "documents", entityKind: "unit", entityId: unit.id })}
              />
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

interface UnitRowProps {
  unit: UnitDto;
  records: Records;
  onEdit: () => void;
  onDocuments: () => void;
}

function UnitRow({ unit, records, onEdit, onDocuments }: UnitRowProps) {
  const { status, lease } = unitStatus(unit.id, records.leases);
  return (
    <tr>
      <td className="strong">{unit.label}</td>
      <td className="muted">{describeSpecs(unit.specs) || "—"}</td>
      <td>{lease ? tenantNames(records.tenants, lease.tenantIds) : "—"}</td>
      <td className="num">{lease ? formatMinor(lease.currentRent, lease.currency) : "—"}</td>
      <td>
        <span className={`pill pill-${status.toLowerCase()}`}>{status}</span>
      </td>
      <td className="num">
        <button
          type="button"
          className="btn-ghost"
          aria-label={`Edit unit ${unit.label}`}
          onClick={onEdit}
        >
          Edit
        </button>
        <button
          type="button"
          className="btn-ghost"
          aria-label={`Documents for unit ${unit.label}`}
          onClick={onDocuments}
        >
          Documents
        </button>
      </td>
    </tr>
  );
}

interface PanelContentProps {
  panel: Panel;
  properties: PropertyDto[];
  call: Call;
  callRaw: RawCall;
  busy: boolean;
  refusal: string | null;
  onRefusal: (message: string | null) => void;
  onSave: (change: () => Promise<unknown>) => Promise<boolean>;
  onClose: () => void;
}

function PanelContent({
  panel,
  properties,
  call,
  callRaw,
  busy,
  refusal,
  onRefusal,
  onSave,
  onClose,
}: PanelContentProps) {
  if (panel.kind === "documents") {
    return (
      <SlideOver title="Documents" refusal={refusal} onClose={onClose}>
        <DocumentsPanel
          call={call}
          callRaw={callRaw}
          entityKind={panel.entityKind}
          entityId={panel.entityId}
          onRefusal={onRefusal}
        />
      </SlideOver>
    );
  }

  if (panel.kind === "addProperty") {
    return (
      <SlideOver title="Add property" refusal={refusal} onClose={onClose}>
        <AddressForm
          title="Add property"
          initial={null}
          busy={busy}
          onCancel={onClose}
          onSubmit={(address) => onSave(() => call("add_property", { address }))}
        />
      </SlideOver>
    );
  }

  const property = properties.find((candidate) => candidate.id === panel.propertyId);
  if (!property) return null;

  if (panel.kind === "editAddress") {
    return (
      <SlideOver title="Edit address" refusal={refusal} onClose={onClose}>
        <PreservedLines address={property.address} />
        <AddressForm
          title="Edit address"
          initial={property.address}
          busy={busy}
          onCancel={onClose}
          onSubmit={(address) =>
            onSave(() => call("edit_property", { propertyId: property.id, address }))
          }
        />
      </SlideOver>
    );
  }

  if (panel.kind === "addUnit") {
    return (
      <SlideOver title="Add unit" refusal={refusal} onClose={onClose}>
        <UnitForm
          title="Add unit"
          initial={null}
          busy={busy}
          onCancel={onClose}
          onSubmit={(label, specs) =>
            onSave(() => call("add_unit", { propertyId: property.id, label, specs }))
          }
        />
      </SlideOver>
    );
  }

  const unit = property.units.find((candidate) => candidate.id === panel.unitId);
  if (!unit) return null;
  const title = `Edit unit ${unit.label}`;
  return (
    <SlideOver title={title} refusal={refusal} onClose={onClose}>
      <UnitForm
        title={title}
        initial={unit}
        busy={busy}
        onCancel={onClose}
        onSubmit={(label, specs) => onSave(() => call("edit_unit", { unitId: unit.id, label, specs }))}
      />
    </SlideOver>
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
        <button type="submit" className="btn-primary" disabled={busy}>
          {title}
        </button>
        <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}
